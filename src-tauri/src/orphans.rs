//! Orphaned application leftover detector inspired by Pearcleaner.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::rules::{normalize_path, paths_equal_platform};

const MAX_APP_SCAN_DEPTH: usize = 4;

const REVERSE_DNS_TLDS: &[&str] = &[
    "com.", "org.", "io.", "net.", "dev.", "app.", "me.", "co.", "ch.", "de.", "fr.", "uk.", "jp.",
    "tv.", "ai.",
];

const SAFE_EXCLUDED_PREFIXES: &[&str] = &[
    "com.apple.",
    "group.com.apple.",
    "com.google.keystone",
    "com.google.softwareupdate",
    "com.google.googleupdater",
    "com.microsoft.autoupdate",
    "com.microsoft.edgemac",
    "com.microsoft.officelicensing",
    "com.microsoft.onedrive",
    "com.adobe.",
    "org.chromium.",
    "com.jetbrains.",
    "com.docker.",
    "dev.orbstack.",
    "com.macleaner.",
    "com.electron.",
    "org.mozilla.",
    "com.crashlytics.",
    "io.sentry.",
    "com.plausiblelabs.",
    "org.sparkle-project.",
    "com.andymatuschak.sparkle",
    "com.dropbox.",
    "org.gpgtools.",
    "com.spotify.client",
    "com.tinyspeck.",
    "com.hnc.discord",
];

/// Index of installed macOS `.app` bundle identifiers and names used to flag orphaned leftovers.
#[derive(Debug, Clone, Default)]
pub struct InstalledAppsIndex {
    installed_ids: HashSet<String>,
    installed_names: HashSet<String>,
    normalized_names: HashSet<String>,
}

impl InstalledAppsIndex {
    /// Scans standard macOS application directories (`/Applications`, `~/Applications`,
    /// `/System/Applications`, `/System/Cryptexes/App/System/Applications`, and
    /// `/System/Library/CoreServices`) up to depth 4 without descending into `.app` bundles.
    #[must_use]
    pub fn build_default() -> Self {
        let mut dirs = vec![
            PathBuf::from("/Applications"),
            PathBuf::from("/System/Applications"),
            PathBuf::from("/System/Cryptexes/App/System/Applications"),
            PathBuf::from("/System/Library/CoreServices"),
        ];
        if let Some(home) = dirs::home_dir() {
            dirs.push(home.join("Applications"));
        }
        Self::build_from_dirs(&dirs)
    }

    /// Scans the provided application directories up to depth 4 to build an installed apps index.
    #[must_use]
    pub fn build_from_dirs(dirs: &[PathBuf]) -> Self {
        let mut index = Self::default();
        let mut visited = HashSet::new();
        for dir in dirs {
            index.scan_dir(dir, 0, &mut visited);
        }
        index
    }

    fn scan_dir(&mut self, dir: &Path, depth: usize, visited: &mut HashSet<PathBuf>) {
        if depth >= MAX_APP_SCAN_DEPTH {
            return;
        }
        let Ok(canonical_dir) = fs::canonicalize(dir) else {
            return;
        };
        if !visited.insert(canonical_dir) {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };

        for entry_result in entries {
            let Ok(entry) = entry_result else {
                continue;
            };
            let path = entry.path();
            if is_app_bundle_path(&path) {
                if fs::metadata(&path).is_ok_and(|meta| meta.is_dir()) {
                    self.index_app_bundle(&path);
                }
                continue;
            }

            if depth + 1 < MAX_APP_SCAN_DEPTH && fs::metadata(&path).is_ok_and(|meta| meta.is_dir())
            {
                self.scan_dir(&path, depth + 1, visited);
            }
        }
    }

    fn index_app_bundle(&mut self, app_path: &Path) {
        if let Some(stem) = app_path.file_stem().and_then(|s| s.to_str()) {
            self.record_name(stem);
        }

        let info_plist = app_path.join("Contents/Info.plist");
        let Ok(value) = plist::Value::from_file(&info_plist) else {
            return;
        };
        let Some(dict) = value.as_dictionary() else {
            return;
        };

        if let Some(bundle_id) = dict
            .get("CFBundleIdentifier")
            .and_then(plist::Value::as_string)
        {
            let trimmed = bundle_id.trim();
            if !trimmed.is_empty() {
                self.installed_ids.insert(trimmed.to_lowercase());
            }
        }
        if let Some(bundle_name) = dict.get("CFBundleName").and_then(plist::Value::as_string) {
            self.record_name(bundle_name);
        }
        if let Some(display_name) = dict
            .get("CFBundleDisplayName")
            .and_then(plist::Value::as_string)
        {
            self.record_name(display_name);
        }
    }

    fn record_name(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let lower = trimmed.to_lowercase();
        let compact = compact_identifier(&lower);
        self.installed_names.insert(lower);
        if !compact.is_empty() {
            self.normalized_names.insert(compact);
        }
    }

    /// Returns `true` if `dir_path` is a direct reverse-DNS child of `~/Library/Caches` or
    /// `~/Library/Application Support` that does not match any excluded prefix or installed app.
    #[must_use]
    pub fn is_likely_orphan(&self, dir_path: &Path, home_dir: &Path) -> bool {
        if self.installed_ids.is_empty() && self.installed_names.is_empty() {
            return false;
        }

        let normalized_dir = normalize_path(dir_path);
        let Some(parent) = normalized_dir.parent() else {
            return false;
        };

        let normalized_home = normalize_path(home_dir);
        let caches_dir = normalize_path(&normalized_home.join("Library/Caches"));
        let app_support_dir = normalize_path(&normalized_home.join("Library/Application Support"));
        if !paths_equal_platform(parent, &caches_dir)
            && !paths_equal_platform(parent, &app_support_dir)
        {
            return false;
        }

        let Some(folder_name) = normalized_dir.file_name().and_then(|n| n.to_str()) else {
            return false;
        };
        if !looks_like_reverse_dns(folder_name) {
            return false;
        }

        let lower = folder_name.to_ascii_lowercase();
        if SAFE_EXCLUDED_PREFIXES
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        {
            return false;
        }

        if self.installed_ids.contains(&lower) {
            return false;
        }
        for installed_id in &self.installed_ids {
            if !installed_id.is_empty()
                && (lower.starts_with(installed_id.as_str())
                    || lower.ends_with(installed_id.as_str()))
            {
                return false;
            }
        }

        if let Some(last_segment) = lower.rsplit('.').next() {
            if self.installed_names.contains(last_segment) {
                return false;
            }
            let compact_last = compact_identifier(last_segment);
            if compact_last.len() >= 3 && self.normalized_names.contains(&compact_last) {
                return false;
            }
        }

        true
    }
}

fn is_app_bundle_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

fn looks_like_reverse_dns(name: &str) -> bool {
    if name.len() < 5
        || name.starts_with('.')
        || name.ends_with('.')
        || name.contains("..")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return false;
    }

    let dot_count = name.bytes().filter(|&b| b == b'.').count();
    if dot_count < 2 {
        return false;
    }

    let lower = name.to_ascii_lowercase();
    REVERSE_DNS_TLDS.iter().any(|tld| lower.starts_with(tld))
}

fn compact_identifier(input: &str) -> String {
    input
        .chars()
        .filter(|ch| !matches!(ch, ' ' | '-' | '_'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "macleaner_orphans_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn write_app_plist(
        apps_dir: &Path,
        rel_app_path: &str,
        bundle_id: &str,
        bundle_name: &str,
        display_name: &str,
    ) {
        let contents_dir = apps_dir.join(rel_app_path).join("Contents");
        fs::create_dir_all(&contents_dir).expect("create app Contents dir");
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key>
    <string>{bundle_id}</string>
    <key>CFBundleName</key>
    <string>{bundle_name}</string>
    <key>CFBundleDisplayName</key>
    <string>{display_name}</string>
</dict>
</plist>
"#
        );
        fs::write(contents_dir.join("Info.plist"), xml).expect("write Info.plist");
    }

    #[test]
    fn installed_apps_and_system_prefixes_are_not_flagged_as_orphans() {
        let base = unique_temp_dir("detect");
        let apps_dir = base.join("Applications");
        let home_dir = base.join("Home");
        fs::create_dir_all(&apps_dir).expect("create apps");
        fs::create_dir_all(&home_dir).expect("create home");

        write_app_plist(
            &apps_dir,
            "SampleStudio.app",
            "com.example.samplestudio",
            "SampleStudio",
            "Sample Studio",
        );
        write_app_plist(
            &apps_dir,
            "Utilities/NestedHelper.app",
            "io.tools.nestedhelper",
            "NestedHelper",
            "Nested Helper",
        );

        let index = InstalledAppsIndex::build_from_dirs(&[apps_dir]);
        let caches = home_dir.join("Library/Caches");
        let app_support = home_dir.join("Library/Application Support");

        assert!(
            !index.is_likely_orphan(&caches.join("com.example.samplestudio"), &home_dir),
            "installed bundle ID should not be an orphan"
        );
        assert!(
            !index.is_likely_orphan(&caches.join("com.example.samplestudio.ShipIt"), &home_dir),
            "helper suffix of installed bundle ID should not be an orphan"
        );
        assert!(
            !index.is_likely_orphan(&app_support.join("io.tools.nestedhelper"), &home_dir),
            "depth-2 installed app should not be an orphan"
        );
        assert!(
            !index.is_likely_orphan(&caches.join("com.apple.Safari"), &home_dir),
            "Apple system bundle ID should not be an orphan"
        );
        assert!(
            !index.is_likely_orphan(&app_support.join("Steam"), &home_dir),
            "non-reverse-DNS Steam folder should not be an orphan"
        );
        assert!(
            !index.is_likely_orphan(&caches.join("CrashReporter"), &home_dir),
            "non-reverse-DNS CrashReporter folder should not be an orphan"
        );
        assert!(
            !index.is_likely_orphan(&caches.join("com.oldvendor.deletedapp/nested"), &home_dir),
            "nested subfolder should not be flagged directly"
        );
        assert!(
            !index.is_likely_orphan(
                &home_dir.join("Library/Logs/com.oldvendor.deletedapp"),
                &home_dir
            ),
            "unsupported root should not be flagged"
        );

        assert!(
            index.is_likely_orphan(&caches.join("com.oldvendor.deletedapp"), &home_dir),
            "uninstalled app cache should be flagged as orphan"
        );
        assert!(
            index.is_likely_orphan(&app_support.join("com.oldvendor.deletedapp"), &home_dir),
            "uninstalled app Application Support should be flagged as orphan"
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn empty_index_fails_closed_and_safe_helper_prefixes_are_excluded() {
        let base = unique_temp_dir("fail_closed_and_prefixes");
        let apps_dir = base.join("Applications");
        let home_dir = base.join("Home");
        fs::create_dir_all(&apps_dir).expect("create apps");
        fs::create_dir_all(&home_dir).expect("create home");

        let caches = home_dir.join("Library/Caches");
        let empty = InstalledAppsIndex::default();
        assert!(
            !empty.is_likely_orphan(&caches.join("com.oldvendor.deletedapp"), &home_dir),
            "empty index must fail closed"
        );

        write_app_plist(
            &apps_dir,
            "SampleApp.app",
            "com.example.sampleapp",
            "SampleApp",
            "Sample App",
        );
        let index = InstalledAppsIndex::build_from_dirs(&[apps_dir]);
        for excluded in [
            "com.plausiblelabs.crashreporter.data",
            "com.google.GoogleUpdater",
            "org.sparkle-project.Sparkle",
            "com.andymatuschak.Sparkle",
            "com.adobe.CCLibrary",
            "com.microsoft.OfficeLicensingV2",
            "com.microsoft.OneDriveUpdater",
            "com.dropbox.dropboxmacupdate",
            "org.gpgtools.updater",
        ] {
            assert!(
                !index.is_likely_orphan(&caches.join(excluded), &home_dir),
                "{excluded} must be excluded from orphan detection"
            );
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_app_subdirs_are_indexed_without_looping() {
        let base = unique_temp_dir("symlink_apps");
        let apps_dir = base.join("Applications");
        let external_dir = base.join("ExternalTools/Nested");
        let home_dir = base.join("Home");
        fs::create_dir_all(&apps_dir).expect("create apps");
        fs::create_dir_all(&external_dir).expect("create external");
        fs::create_dir_all(&home_dir).expect("create home");

        write_app_plist(
            &external_dir,
            "LinkedTool.app",
            "dev.external.linkedtool",
            "LinkedTool",
            "Linked Tool",
        );

        std::os::unix::fs::symlink(base.join("ExternalTools"), apps_dir.join("LinkedSuite"))
            .expect("create external subdir symlink");
        std::os::unix::fs::symlink(&apps_dir, apps_dir.join("SelfCycle"))
            .expect("create cyclic symlink");

        let index = InstalledAppsIndex::build_from_dirs(&[apps_dir]);
        let caches = home_dir.join("Library/Caches");

        assert!(
            !index.is_likely_orphan(&caches.join("dev.external.linkedtool"), &home_dir),
            "app inside symlinked subdirectory should be indexed"
        );
        assert!(
            index.is_likely_orphan(&caches.join("com.oldvendor.deletedapp"), &home_dir),
            "unrelated uninstalled app should still be flagged"
        );

        let _ = fs::remove_dir_all(&base);
    }
}
