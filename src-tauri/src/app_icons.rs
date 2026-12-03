//! Safe, allowlisted native macOS `.app` icon PNG resolver with disk caching.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::cli::run_command_with_timeout;
use crate::rules::normalize_path;

const MAX_REGISTERED_APPS: usize = 512;
const MAX_ICON_ID_LEN: usize = 64;
const MAX_ICON_PNG_BYTES: u64 = 512 * 1024;
const MAX_CACHED_ICON_FILES: usize = 256;
const STALE_TMP_AGE: Duration = Duration::from_secs(60);
const SIPS_TIMEOUT: Duration = Duration::from_secs(3);
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

static TMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Default)]
pub struct AppIconRegistry {
    entries: RwLock<HashMap<String, PathBuf>>,
    cache_dir: Option<PathBuf>,
}

impl AppIconRegistry {
    #[must_use]
    pub fn new(cache_dir: Option<PathBuf>) -> Self {
        Self {
            entries: RwLock::new(HashMap::new()),
            cache_dir,
        }
    }

    /// Computes a deterministic opaque ASCII icon identifier from a normalized app path.
    #[must_use]
    pub fn make_icon_id(app_path: &Path) -> String {
        const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
        const FNV_PRIME: u64 = 0x0100_0000_01b3;

        let normalized = normalize_path(app_path);
        let mut hash = FNV_OFFSET_BASIS;
        for byte in normalized.to_string_lossy().as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        format!("app_{hash:016x}")
    }

    /// Replaces the registered allowlist of `(icon_id, app_path)` entries (capped at 512).
    pub fn register_apps(&self, items: &[(String, PathBuf)]) {
        let mut next = HashMap::with_capacity(items.len().min(MAX_REGISTERED_APPS));
        for (icon_id, app_path) in items {
            if next.len() >= MAX_REGISTERED_APPS {
                break;
            }
            if !is_valid_icon_id(icon_id) {
                continue;
            }
            next.insert(icon_id.clone(), normalize_path(app_path));
        }
        let mut guard = self
            .entries
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = next;
    }

    /// Resolves a registered `icon_id` to 64x64 PNG bytes, using an mtime-keyed cache when available.
    #[must_use]
    pub fn resolve_icon_png(&self, icon_id: &str) -> Option<Vec<u8>> {
        if !is_valid_icon_id(icon_id) {
            return None;
        }

        let app_path = self
            .entries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(icon_id)
            .cloned()?;

        let icns_path = resolve_icns_path(&app_path)?;
        let icns_meta = fs::symlink_metadata(&icns_path).ok()?;
        if icns_meta.file_type().is_symlink() || !icns_meta.file_type().is_file() {
            return None;
        }

        let mtime_secs = icns_meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());

        let (work_dir, cache_target) = if let Some(base) = self.cache_dir.as_deref() {
            let icons_dir = ensure_real_icons_dir(base)?;
            let cached_name = format!("{icon_id}_{mtime_secs}.png");
            let cached = icons_dir.join(&cached_name);
            if let Some(bytes) = read_verified_png(&cached) {
                return Some(bytes);
            }
            (icons_dir, Some((cached, cached_name)))
        } else {
            (std::env::temp_dir(), None)
        };

        let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = work_dir.join(format!(
            ".{icon_id}_{mtime_secs}_{}_{seq}.tmp.png",
            std::process::id()
        ));

        if !icns_path.is_absolute() || !tmp_path.is_absolute() {
            return None;
        }

        let icns_str = icns_path.to_str()?;
        let tmp_str = tmp_path.to_str()?;
        let output = run_command_with_timeout(
            Path::new("/usr/bin/sips"),
            &[
                "-s", "format", "png", "-z", "64", "64", icns_str, "--out", tmp_str,
            ],
            SIPS_TIMEOUT,
        )
        .ok();

        let Some(output) = output.filter(|out| out.success) else {
            let _ = fs::remove_file(&tmp_path);
            return None;
        };
        let _ = output;

        let Some(bytes) = read_verified_png(&tmp_path) else {
            let _ = fs::remove_file(&tmp_path);
            return None;
        };

        if let Some((dest, cached_name)) = cache_target {
            if fs::rename(&tmp_path, &dest).is_err() {
                let _ = fs::remove_file(&tmp_path);
            } else {
                prune_icon_cache_with_limits(
                    &work_dir,
                    icon_id,
                    &cached_name,
                    MAX_CACHED_ICON_FILES,
                    STALE_TMP_AGE,
                );
            }
        } else {
            let _ = fs::remove_file(&tmp_path);
        }

        Some(bytes)
    }
}

#[must_use]
fn is_valid_icon_id(icon_id: &str) -> bool {
    !icon_id.is_empty()
        && icon_id.len() <= MAX_ICON_ID_LEN
        && !icon_id.contains('/')
        && !icon_id.contains('\\')
        && !icon_id.contains("..")
        && icon_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

#[must_use]
fn is_real_non_symlink_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.file_type().is_dir())
}

#[must_use]
fn is_real_non_symlink_file(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.file_type().is_file())
}

#[must_use]
fn is_safe_resource_filename(name: &str) -> bool {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains('\0') {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    )
}

fn read_plist_string(dict: &plist::Dictionary, key: &str) -> Option<String> {
    dict.get(key)
        .and_then(plist::Value::as_string)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

/// Resolves a real non-symlink `.icns` resource path inside an `.app` bundle.
#[must_use]
pub(crate) fn resolve_icns_path(app_path: &Path) -> Option<PathBuf> {
    if !is_real_non_symlink_dir(app_path) {
        return None;
    }
    let contents_dir = app_path.join("Contents");
    if !is_real_non_symlink_dir(&contents_dir) {
        return None;
    }
    let resources_dir = contents_dir.join("Resources");
    if !is_real_non_symlink_dir(&resources_dir) {
        return None;
    }

    let info_plist = contents_dir.join("Info.plist");
    if is_real_non_symlink_file(&info_plist) {
        if let Some(dict) = plist::Value::from_file(&info_plist)
            .ok()
            .and_then(plist::Value::into_dictionary)
        {
            for key in ["CFBundleIconFile", "CFBundleIconName"] {
                let Some(raw_name) = read_plist_string(&dict, key) else {
                    continue;
                };
                if !is_safe_resource_filename(&raw_name) {
                    continue;
                }

                let exact = resources_dir.join(&raw_name);
                if is_real_non_symlink_file(&exact) {
                    return Some(exact);
                }

                if !raw_name.to_ascii_lowercase().ends_with(".icns") {
                    let with_ext = resources_dir.join(format!("{raw_name}.icns"));
                    if is_real_non_symlink_file(&with_ext) {
                        return Some(with_ext);
                    }
                }
            }
        }
    }

    let entries = fs::read_dir(&resources_dir).ok()?;
    let mut fallback_candidates: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("icns"))
                && is_real_non_symlink_file(path)
        })
        .collect();
    fallback_candidates.sort();
    fallback_candidates.into_iter().next()
}

fn ensure_real_icons_dir(base: &Path) -> Option<PathBuf> {
    if let Ok(meta) = fs::symlink_metadata(base) {
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            return None;
        }
    }
    let icons_dir = base.join("icons");
    match fs::symlink_metadata(&icons_dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return None;
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(&icons_dir).ok()?;
            if !is_real_non_symlink_dir(&icons_dir) {
                return None;
            }
        }
        Err(_) => return None,
    }
    Some(icons_dir)
}

fn prune_icon_cache_with_limits(
    icons_dir: &Path,
    active_icon_id: &str,
    keep_filename: &str,
    max_files: usize,
    stale_tmp_age: Duration,
) {
    let Ok(entries) = fs::read_dir(icons_dir) else {
        return;
    };
    let active_prefix = format!("{active_icon_id}_");
    let now = SystemTime::now();
    let mut keep_present = false;
    let mut other_pngs: Vec<(SystemTime, PathBuf)> = Vec::new();

    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };

        if name.ends_with(".tmp.png") {
            let is_stale = stale_tmp_age.is_zero()
                || meta
                    .modified()
                    .ok()
                    .and_then(|mtime| now.duration_since(mtime).ok())
                    .is_some_and(|age| age >= stale_tmp_age);
            if is_stale {
                let _ = fs::remove_file(&path);
            }
            continue;
        }

        if name == keep_filename {
            keep_present = true;
            continue;
        }

        if name.starts_with(&active_prefix) && name.ends_with(".png") {
            let _ = fs::remove_file(&path);
            continue;
        }

        if name.ends_with(".png") {
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            other_pngs.push((modified, path));
        }
    }

    let kept_slots = usize::from(keep_present);
    let max_others = max_files.saturating_sub(kept_slots);
    if other_pngs.len() > max_others {
        other_pngs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let to_evict = other_pngs.len() - max_others;
        for (_, old_path) in other_pngs.into_iter().take(to_evict) {
            let _ = fs::remove_file(old_path);
        }
    }
}

fn read_verified_png(path: &Path) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return None;
    }
    if meta.len() < PNG_MAGIC.len() as u64 || meta.len() > MAX_ICON_PNG_BYTES {
        return None;
    }

    let file = File::open(path).ok()?;
    let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    file.take(MAX_ICON_PNG_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() < PNG_MAGIC.len()
        || !bytes.starts_with(PNG_MAGIC)
        || u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_ICON_PNG_BYTES
    {
        return None;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "macleaner_app_icons_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn write_info_plist(app_dir: &Path, body: &str) {
        let contents = app_dir.join("Contents");
        fs::create_dir_all(contents.join("Resources")).expect("create Resources dir");
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
{body}
</dict></plist>"#
        );
        fs::write(contents.join("Info.plist"), xml).expect("write Info.plist");
    }

    #[test]
    fn make_icon_id_is_deterministic_and_safe_charset() {
        let id1 = AppIconRegistry::make_icon_id(Path::new("/Applications/Sample.app"));
        let id2 = AppIconRegistry::make_icon_id(Path::new("/Applications/Sample.app/"));
        let id3 = AppIconRegistry::make_icon_id(Path::new("/Applications/Other.app"));

        assert_eq!(id1, id2);
        assert_ne!(id1, id3);
        assert!(id1.starts_with("app_"));
        assert!(id1.len() <= MAX_ICON_ID_LEN);
        assert!(id1.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
    }

    #[test]
    fn resolve_icon_png_rejects_unregistered_traversal_and_slashes() {
        let root = unique_temp_dir("reject_invalid");
        let registry = AppIconRegistry::new(Some(root.join("cache")));

        assert!(registry.resolve_icon_png("").is_none());
        assert!(registry.resolve_icon_png("../etc/passwd").is_none());
        assert!(registry.resolve_icon_png("foo/bar").is_none());
        assert!(registry.resolve_icon_png("foo\\bar").is_none());
        assert!(registry.resolve_icon_png("app_0123456789abcdef").is_none());
        assert!(registry.resolve_icon_png(&"a".repeat(65)).is_none());

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn resolve_icns_path_handles_bundle_icon_file_and_rejects_symlinks() {
        let root = unique_temp_dir("icns_resolve");

        // 1. CFBundleIconFile without .icns suffix
        let app_no_ext = root.join("NoExt.app");
        write_info_plist(
            &app_no_ext,
            "<key>CFBundleIconFile</key><string>AppIcon</string>",
        );
        let expected_no_ext = app_no_ext.join("Contents/Resources/AppIcon.icns");
        fs::write(&expected_no_ext, b"fake-icns").expect("write AppIcon.icns");
        assert_eq!(resolve_icns_path(&app_no_ext), Some(expected_no_ext));

        // 2. CFBundleIconFile with .icns suffix
        let app_with_ext = root.join("WithExt.app");
        write_info_plist(
            &app_with_ext,
            "<key>CFBundleIconFile</key><string>Custom.icns</string>",
        );
        let expected_with_ext = app_with_ext.join("Contents/Resources/Custom.icns");
        fs::write(&expected_with_ext, b"fake-icns").expect("write Custom.icns");
        assert_eq!(resolve_icns_path(&app_with_ext), Some(expected_with_ext));

        // 3. Symlinked .icns must be rejected
        let secret = root.join("secret.icns");
        fs::write(&secret, b"secret").expect("write secret");
        let app_symlink_icon = root.join("SymlinkIcon.app");
        write_info_plist(
            &app_symlink_icon,
            "<key>CFBundleIconFile</key><string>Linked.icns</string>",
        );
        std::os::unix::fs::symlink(
            &secret,
            app_symlink_icon.join("Contents/Resources/Linked.icns"),
        )
        .expect("symlink icns");
        assert_eq!(resolve_icns_path(&app_symlink_icon), None);

        // 4. Path traversal inside CFBundleIconFile must be rejected
        let app_traversal = root.join("Traversal.app");
        write_info_plist(
            &app_traversal,
            "<key>CFBundleIconFile</key><string>../../../secret.icns</string>",
        );
        assert_eq!(resolve_icns_path(&app_traversal), None);

        // 5. Fallback to first real .icns in Resources when plist icon is absent
        let app_fallback = root.join("Fallback.app");
        write_info_plist(&app_fallback, "");
        let fallback_icns = app_fallback.join("Contents/Resources/Zeta.icns");
        fs::write(&fallback_icns, b"fallback").expect("write fallback icns");
        assert_eq!(resolve_icns_path(&app_fallback), Some(fallback_icns));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn read_verified_png_requires_png_magic_bytes() {
        let root = unique_temp_dir("png_magic");
        let fake_png = root.join("fake.png");
        fs::write(&fake_png, b"not a png payload").expect("write fake png");
        assert_eq!(read_verified_png(&fake_png), None);

        let valid_png = root.join("valid.png");
        let payload = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
        fs::write(&valid_png, payload).expect("write valid png");
        assert_eq!(read_verified_png(&valid_png), Some(payload.to_vec()));

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn resolve_icon_png_rejects_symlinked_icons_dir() {
        let root = unique_temp_dir("symlink_icons_dir");
        let app_dir = root.join("Demo.app");
        write_info_plist(
            &app_dir,
            "<key>CFBundleIconFile</key><string>AppIcon.icns</string>",
        );
        let icns_path = app_dir.join("Contents/Resources/AppIcon.icns");
        fs::write(&icns_path, b"fake-icns").expect("write icns");

        let outside_dir = root.join("outside");
        fs::create_dir_all(&outside_dir).expect("create outside dir");
        let cache_base = root.join("cache");
        fs::create_dir_all(&cache_base).expect("create cache base");
        std::os::unix::fs::symlink(&outside_dir, cache_base.join("icons"))
            .expect("symlink icons dir");

        let icon_id = AppIconRegistry::make_icon_id(&app_dir);
        let mtime = fs::symlink_metadata(&icns_path)
            .expect("meta")
            .modified()
            .expect("mtime")
            .duration_since(UNIX_EPOCH)
            .expect("epoch")
            .as_secs();
        fs::write(
            outside_dir.join(format!("{icon_id}_{mtime}.png")),
            b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR",
        )
        .expect("write cached png in outside dir");

        let registry = AppIconRegistry::new(Some(cache_base));
        registry.register_apps(&[(icon_id.clone(), app_dir)]);
        assert_eq!(
            registry.resolve_icon_png(&icon_id),
            None,
            "symlinked icons_dir must be rejected"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn prune_icon_cache_removes_stale_versions_leftover_tmps_and_enforces_cap() {
        let root = unique_temp_dir("prune_cache");
        let icons_dir = root.join("icons");
        fs::create_dir_all(&icons_dir).expect("create icons dir");

        let stale_same = icons_dir.join("app_aaa_100.png");
        let active_keep = icons_dir.join("app_aaa_200.png");
        let stale_tmp = icons_dir.join(".app_bbb_100_1_0.tmp.png");
        let old_other = icons_dir.join("app_old_1.png");
        let mid_other = icons_dir.join("app_mid_2.png");
        let new_other = icons_dir.join("app_new_3.png");

        fs::write(&stale_same, PNG_MAGIC).expect("write stale_same");
        fs::write(&stale_tmp, PNG_MAGIC).expect("write stale_tmp");
        fs::write(&old_other, PNG_MAGIC).expect("write old_other");
        std::thread::sleep(Duration::from_millis(15));
        fs::write(&mid_other, PNG_MAGIC).expect("write mid_other");
        std::thread::sleep(Duration::from_millis(15));
        fs::write(&new_other, PNG_MAGIC).expect("write new_other");
        fs::write(&active_keep, PNG_MAGIC).expect("write active_keep");

        prune_icon_cache_with_limits(&icons_dir, "app_aaa", "app_aaa_200.png", 3, Duration::ZERO);

        assert!(
            !stale_same.exists(),
            "stale icon for active id must be pruned"
        );
        assert!(!stale_tmp.exists(), "stale .tmp.png must be pruned");
        assert!(active_keep.exists(), "active icon must be retained");
        assert!(
            !old_other.exists(),
            "oldest cached icon must be evicted under cap"
        );
        assert!(mid_other.exists(), "newer cached icons should be retained");
        assert!(new_other.exists(), "newest cached icons should be retained");

        let _ = fs::remove_dir_all(&root);
    }
}
