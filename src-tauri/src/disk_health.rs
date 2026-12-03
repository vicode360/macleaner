//! Native macOS disk health telemetry (APFS purgeable-aware) and Full Disk Access checks.

#[cfg(target_os = "macos")]
use std::ffi::CString;
use std::fs;
use std::io::ErrorKind;
#[cfg(target_os = "macos")]
use std::mem::MaybeUninit;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sysinfo::Disks;

use crate::cli::run_command_with_timeout;

const DEFAULT_VOLUME_NAME: &str = "Macintosh HD";
const FDA_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";
const OPEN_SETTINGS_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskHealth {
    pub volume_name: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub used_percent: u8,
    #[serde(default)]
    pub purgeable_bytes: u64,
    #[serde(default)]
    pub finder_available_bytes: u64,
}

#[must_use]
pub(crate) fn build_disk_health(
    volume_name: String,
    total_bytes: u64,
    statvfs_available: u64,
    important_available: Option<u64>,
) -> DiskHealth {
    let normalized_name = if volume_name.trim().is_empty() {
        DEFAULT_VOLUME_NAME.to_string()
    } else {
        volume_name
    };
    let finder_available_bytes = important_available
        .unwrap_or(statvfs_available)
        .max(statvfs_available)
        .min(total_bytes);
    let available_bytes = statvfs_available.min(total_bytes);
    let purgeable_bytes = finder_available_bytes.saturating_sub(available_bytes);
    let used_bytes = total_bytes.saturating_sub(finder_available_bytes);
    let used_percent = if total_bytes == 0 {
        0
    } else {
        let pct = (u128::from(used_bytes).saturating_mul(100) / u128::from(total_bytes)).min(100);
        u8::try_from(pct).unwrap_or(100)
    };

    DiskHealth {
        volume_name: normalized_name,
        total_bytes,
        available_bytes,
        used_bytes,
        used_percent,
        purgeable_bytes,
        finder_available_bytes,
    }
}

/// Reads volume usage statistics for the primary macOS data volume, including APFS purgeable space.
#[must_use]
pub fn read_disk_health() -> DiskHealth {
    #[cfg(target_os = "macos")]
    if let Some(health) = read_macos_disk_health() {
        return health;
    }

    read_disk_health_sysinfo()
}

#[cfg(target_os = "macos")]
fn read_macos_disk_health() -> Option<DiskHealth> {
    let target_path = if Path::new("/System/Volumes/Data").exists() {
        "/System/Volumes/Data"
    } else {
        "/"
    };

    let (total_bytes, statvfs_available) = statvfs_bytes(target_path)?;
    if total_bytes == 0 {
        return None;
    }

    let (volume_name, important_available) = query_macos_volume_metadata(target_path);
    Some(build_disk_health(
        volume_name.unwrap_or_else(|| DEFAULT_VOLUME_NAME.to_string()),
        total_bytes,
        statvfs_available,
        important_available,
    ))
}

#[cfg(target_os = "macos")]
fn statvfs_bytes(path: &str) -> Option<(u64, u64)> {
    let c_path = CString::new(path).ok()?;
    let mut stat = MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: `c_path` is a valid NUL-terminated path and `stat` points to writable `statvfs` storage.
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: `statvfs` succeeded (rc == 0), so `stat` is fully initialized.
    let stat = unsafe { stat.assume_init() };

    let raw_unit = if stat.f_frsize > 0 {
        stat.f_frsize
    } else {
        stat.f_bsize
    };
    #[allow(clippy::useless_conversion)]
    let unit = u64::from(raw_unit);
    #[allow(clippy::useless_conversion)]
    let blocks = u64::from(stat.f_blocks);
    #[allow(clippy::useless_conversion)]
    let bavail = u64::from(stat.f_bavail);

    Some((unit.saturating_mul(blocks), unit.saturating_mul(bavail)))
}

#[cfg(target_os = "macos")]
fn query_macos_volume_metadata(target_path: &str) -> (Option<String>, Option<u64>) {
    use objc2_foundation::{
        NSNumber, NSString, NSURLVolumeAvailableCapacityForImportantUsageKey, NSURLVolumeNameKey,
        NSURL,
    };

    objc2::rc::autoreleasepool(|_| {
        let ns_path = NSString::from_str(target_path);
        let url = NSURL::fileURLWithPath(&ns_path);

        let important_available = {
            let mut value = None;
            // SAFETY: `NSURLVolumeAvailableCapacityForImportantUsageKey` is a valid Foundation key
            // and `value` receives an optional retained `NSNumber` object from Cocoa.
            let ok = unsafe {
                url.getResourceValue_forKey_error(
                    &mut value,
                    NSURLVolumeAvailableCapacityForImportantUsageKey,
                )
            }
            .is_ok();
            if ok {
                value
                    .and_then(|obj| obj.downcast::<NSNumber>().ok())
                    .and_then(|num| u64::try_from(num.longLongValue()).ok())
            } else {
                None
            }
        };

        let read_volume_name = |path: &str| -> Option<String> {
            let p = NSString::from_str(path);
            let u = NSURL::fileURLWithPath(&p);
            let mut value = None;
            // SAFETY: `NSURLVolumeNameKey` is a valid Foundation key and `value` receives an
            // optional retained `NSString` object from Cocoa.
            let ok =
                unsafe { u.getResourceValue_forKey_error(&mut value, NSURLVolumeNameKey) }.is_ok();
            if !ok {
                return None;
            }
            let name = value
                .and_then(|obj| obj.downcast::<NSString>().ok())
                .map(|s| s.to_string())?;
            let trimmed = name.trim();
            if trimmed.is_empty() || trimmed == "Data" {
                None
            } else {
                Some(trimmed.to_string())
            }
        };

        let volume_name = read_volume_name(target_path).or_else(|| {
            if target_path == "/" {
                None
            } else {
                read_volume_name("/")
            }
        });

        (volume_name, important_available)
    })
}

fn read_disk_health_sysinfo() -> DiskHealth {
    let disks = Disks::new_with_refreshed_list();
    let chosen = disks
        .iter()
        .find(|disk| disk.mount_point() == Path::new("/System/Volumes/Data"))
        .or_else(|| {
            disks
                .iter()
                .find(|disk| disk.mount_point() == Path::new("/"))
        })
        .or_else(|| disks.iter().find(|disk| disk.total_space() > 0));

    let Some(disk) = chosen else {
        return build_disk_health(DEFAULT_VOLUME_NAME.to_string(), 0, 0, None);
    };

    let raw_name = disk.name().to_string_lossy();
    let volume_name = if raw_name.trim().is_empty() || raw_name == "Data" {
        DEFAULT_VOLUME_NAME.to_string()
    } else {
        raw_name.into_owned()
    };

    build_disk_health(
        volume_name,
        disk.total_space(),
        disk.available_space(),
        None,
    )
}

#[derive(Debug, Clone, Copy)]
enum FdaProbeKind {
    Dir,
    File,
}

#[must_use]
fn probe_full_disk_access(probes: &[(FdaProbeKind, &Path)]) -> bool {
    let mut any_accessible = false;
    for &(kind, path) in probes {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == ErrorKind::PermissionDenied => return false,
            Err(_) => continue,
        };
        match kind {
            FdaProbeKind::Dir => {
                if !meta.file_type().is_dir() {
                    continue;
                }
                match fs::read_dir(path) {
                    Ok(_) => any_accessible = true,
                    Err(err) if err.kind() == ErrorKind::PermissionDenied => return false,
                    Err(_) => {}
                }
            }
            FdaProbeKind::File => {
                if !meta.file_type().is_file() {
                    continue;
                }
                match fs::File::open(path) {
                    Ok(_) => any_accessible = true,
                    Err(err) if err.kind() == ErrorKind::PermissionDenied => return false,
                    Err(_) => {}
                }
            }
        }
    }
    any_accessible
}

/// Checks whether the current process has Full Disk Access by probing existing TCC-gated paths.
#[must_use]
pub fn check_full_disk_access(home_dir: &Path) -> bool {
    let user_tcc = home_dir.join("Library/Application Support/com.apple.TCC/TCC.db");
    let system_tcc = Path::new("/Library/Application Support/com.apple.TCC/TCC.db");
    let mail_dir = home_dir.join("Library/Mail");
    let safari_dir = home_dir.join("Library/Safari");

    probe_full_disk_access(&[
        (FdaProbeKind::File, user_tcc.as_path()),
        (FdaProbeKind::File, system_tcc),
        (FdaProbeKind::Dir, mail_dir.as_path()),
        (FdaProbeKind::Dir, safari_dir.as_path()),
    ])
}

/// Opens macOS System Settings directly to the Full Disk Access privacy pane.
///
/// # Errors
/// Returns an error if `/usr/bin/open` cannot be launched or exits with a non-zero status.
pub fn open_full_disk_access_settings() -> Result<(), String> {
    let output = run_command_with_timeout(
        Path::new("/usr/bin/open"),
        &[FDA_SETTINGS_URL],
        OPEN_SETTINGS_TIMEOUT,
    )
    .map_err(|err| format!("Failed to open Full Disk Access settings: {err}"))?;

    if output.success {
        Ok(())
    } else {
        let detail = output.stderr.trim();
        if detail.is_empty() {
            Err("Failed to open Full Disk Access settings.".to_string())
        } else {
            Err(format!(
                "Failed to open Full Disk Access settings: {detail}"
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "macleaner_disk_health_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn build_disk_health_computes_purgeable_and_finder_available() {
        let total = 500_000_000_000_u64;
        let statvfs_avail = 100_000_000_000_u64;
        let important_avail = 150_000_000_000_u64;

        let health = build_disk_health(
            "Macintosh HD".to_string(),
            total,
            statvfs_avail,
            Some(important_avail),
        );
        assert_eq!(health.volume_name, "Macintosh HD");
        assert_eq!(health.total_bytes, total);
        assert_eq!(health.available_bytes, statvfs_avail);
        assert_eq!(health.finder_available_bytes, important_avail);
        assert_eq!(health.purgeable_bytes, 50_000_000_000);
        assert_eq!(health.used_bytes, 350_000_000_000);
        assert_eq!(health.used_percent, 70);
    }

    #[test]
    fn build_disk_health_handles_zero_purgeable_overflow_and_zero_total() {
        let no_important = build_disk_health("Macintosh HD".to_string(), 1000, 400, None);
        assert_eq!(no_important.available_bytes, 400);
        assert_eq!(no_important.finder_available_bytes, 400);
        assert_eq!(no_important.purgeable_bytes, 0);
        assert_eq!(no_important.used_bytes, 600);
        assert_eq!(no_important.used_percent, 60);

        let lower_important = build_disk_health("Macintosh HD".to_string(), 1000, 400, Some(300));
        assert_eq!(lower_important.finder_available_bytes, 400);
        assert_eq!(lower_important.purgeable_bytes, 0);

        let clamped = build_disk_health("Macintosh HD".to_string(), 1000, 1500, Some(2000));
        assert_eq!(clamped.available_bytes, 1000);
        assert_eq!(clamped.finder_available_bytes, 1000);
        assert_eq!(clamped.purgeable_bytes, 0);
        assert_eq!(clamped.used_bytes, 0);
        assert_eq!(clamped.used_percent, 0);

        let zero_total = build_disk_health(String::new(), 0, 100, Some(200));
        assert_eq!(zero_total.volume_name, DEFAULT_VOLUME_NAME);
        assert_eq!(zero_total.total_bytes, 0);
        assert_eq!(zero_total.available_bytes, 0);
        assert_eq!(zero_total.finder_available_bytes, 0);
        assert_eq!(zero_total.purgeable_bytes, 0);
        assert_eq!(zero_total.used_bytes, 0);
        assert_eq!(zero_total.used_percent, 0);
    }

    #[test]
    fn read_disk_health_returns_consistent_volume_metrics() {
        let health = read_disk_health();
        assert!(health.total_bytes > 0);
        assert!(health.available_bytes <= health.total_bytes);
        assert!(health.finder_available_bytes >= health.available_bytes);
        assert!(health.finder_available_bytes <= health.total_bytes);
        assert_eq!(
            health.purgeable_bytes,
            health
                .finder_available_bytes
                .saturating_sub(health.available_bytes)
        );
        assert!(health.used_percent <= 100);
    }

    #[cfg(unix)]
    #[test]
    fn check_full_disk_access_handles_missing_readable_and_denied_probes() {
        use std::os::unix::fs::PermissionsExt;

        let root = unique_temp_dir("fda_probes");

        // (a) No probes exist -> false
        let missing_file = root.join("missing/TCC.db");
        let missing_dir = root.join("missing/Mail");
        assert!(
            !probe_full_disk_access(&[
                (FdaProbeKind::File, missing_file.as_path()),
                (FdaProbeKind::Dir, missing_dir.as_path()),
            ]),
            "no existing probes must return false"
        );

        // (b) Existing readable probe without PermissionDenied -> true
        let readable_dir = root.join("Library/Safari");
        let readable_tcc = root.join("Library/Application Support/com.apple.TCC/TCC.db");
        fs::create_dir_all(&readable_dir).expect("create Safari dir");
        fs::create_dir_all(readable_tcc.parent().expect("parent")).expect("create TCC dir");
        fs::write(&readable_tcc, b"sqlite").expect("write mock TCC.db");
        assert!(probe_full_disk_access(&[
            (FdaProbeKind::File, readable_tcc.as_path()),
            (FdaProbeKind::Dir, readable_dir.as_path()),
        ]));

        // (c) First probe PermissionDenied + second probe Ok -> false (file denied)
        let denied_file = root.join("locked_tcc.db");
        fs::write(&denied_file, b"locked").expect("write locked file");
        fs::set_permissions(&denied_file, fs::Permissions::from_mode(0o000)).expect("lock file");
        let file_denied_res = probe_full_disk_access(&[
            (FdaProbeKind::File, denied_file.as_path()),
            (FdaProbeKind::Dir, readable_dir.as_path()),
        ]);
        let _ = fs::set_permissions(&denied_file, fs::Permissions::from_mode(0o644));
        assert!(
            !file_denied_res,
            "PermissionDenied on first file probe must return false even when second probe is Ok"
        );

        // (d) First probe PermissionDenied + second probe Ok -> false (dir denied)
        let denied_dir = root.join("Library/Mail");
        fs::create_dir_all(&denied_dir).expect("create locked Mail dir");
        fs::set_permissions(&denied_dir, fs::Permissions::from_mode(0o000)).expect("lock Mail dir");
        let dir_denied_res = probe_full_disk_access(&[
            (FdaProbeKind::Dir, denied_dir.as_path()),
            (FdaProbeKind::Dir, readable_dir.as_path()),
        ]);
        // Also test symlink_metadata PermissionDenied (child inside 0o000 parent dir)
        let nested_in_locked = denied_dir.join("TCC.db");
        let meta_denied_res = probe_full_disk_access(&[
            (FdaProbeKind::File, nested_in_locked.as_path()),
            (FdaProbeKind::Dir, readable_dir.as_path()),
        ]);
        let _ = fs::set_permissions(&denied_dir, fs::Permissions::from_mode(0o755));
        let _ = fs::remove_dir_all(&root);

        assert!(
            !dir_denied_res,
            "PermissionDenied on first dir probe must return false even when second probe is Ok"
        );
        assert!(
            !meta_denied_res,
            "PermissionDenied from symlink_metadata must immediately return false"
        );
    }
}
