//! Complete macOS application uninstaller with strict leftover tracing and Trash-based removal.

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::cli::run_command_with_timeout;
use crate::rules::{
    has_unsafe_raw_path_syntax, normalize_path, path_starts_with_platform, paths_equal_platform,
    verified_dir_under_home, RuleEngine,
};
use crate::scanner::{dir_disk_size, effective_file_size, TrashFailure};

const MAX_USER_APP_DEPTH: usize = 2;
const MIN_APP_NAME_MATCH_LEN: usize = 3;
const PS_TIMEOUT: Duration = Duration::from_secs(2);
const ADMIN_PERMISSION_ERROR: &str =
    "Administrator permission is required to move this app from /Applications to Trash.";

const GENERIC_APP_NAMES: &[&str] = &[
    "app",
    "apps",
    "application",
    "applications",
    "mac",
    "macos",
    "pro",
    "data",
    "tool",
    "tools",
    "helper",
    "client",
    "server",
    "cache",
    "caches",
    "log",
    "logs",
    "temp",
    "tmp",
    "system",
    "apple",
    "macleaner",
    "default",
    "common",
    "shared",
    "local",
    "config",
    "settings",
    "user",
    "users",
    "files",
    "update",
    "updater",
    "installer",
    "service",
    "daemon",
    "agent",
];

#[derive(Debug, Clone, Copy)]
enum LeftoverMatchRule {
    BundleIdOrAppName,
    BundleIdExact,
    BundleIdPlist,
    GroupContainer,
    SavedState,
    HttpStorage,
}

#[derive(Debug, Clone, Copy)]
struct LeftoverContainerSpec {
    kind: &'static str,
    rel_dir: &'static str,
    rule: LeftoverMatchRule,
}

const LEFTOVER_CONTAINERS: &[LeftoverContainerSpec] = &[
    LeftoverContainerSpec {
        kind: "app_support",
        rel_dir: "Library/Application Support",
        rule: LeftoverMatchRule::BundleIdOrAppName,
    },
    LeftoverContainerSpec {
        kind: "caches",
        rel_dir: "Library/Caches",
        rule: LeftoverMatchRule::BundleIdOrAppName,
    },
    LeftoverContainerSpec {
        kind: "preferences",
        rel_dir: "Library/Preferences",
        rule: LeftoverMatchRule::BundleIdPlist,
    },
    LeftoverContainerSpec {
        kind: "containers",
        rel_dir: "Library/Containers",
        rule: LeftoverMatchRule::BundleIdExact,
    },
    LeftoverContainerSpec {
        kind: "group_containers",
        rel_dir: "Library/Group Containers",
        rule: LeftoverMatchRule::GroupContainer,
    },
    LeftoverContainerSpec {
        kind: "logs",
        rel_dir: "Library/Logs",
        rule: LeftoverMatchRule::BundleIdOrAppName,
    },
    LeftoverContainerSpec {
        kind: "saved_state",
        rel_dir: "Library/Saved Application State",
        rule: LeftoverMatchRule::SavedState,
    },
    LeftoverContainerSpec {
        kind: "launch_agents",
        rel_dir: "Library/LaunchAgents",
        rule: LeftoverMatchRule::BundleIdPlist,
    },
    LeftoverContainerSpec {
        kind: "http_storages",
        rel_dir: "Library/HTTPStorages",
        rule: LeftoverMatchRule::HttpStorage,
    },
    LeftoverContainerSpec {
        kind: "webkit",
        rel_dir: "Library/WebKit",
        rule: LeftoverMatchRule::BundleIdExact,
    },
];

/// A single verified leftover file or directory belonging to an installed macOS application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppLeftover {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub selected_by_default: bool,
}

/// An installed user macOS `.app` bundle along with its traced `~/Library` leftovers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledAppEntry {
    pub id: String,
    pub name: String,
    pub bundle_id: Option<String>,
    pub version: Option<String>,
    pub app_path: String,
    pub app_size_bytes: u64,
    pub leftovers_size_bytes: u64,
    pub total_size_bytes: u64,
    pub is_running: bool,
    pub leftovers: Vec<AppLeftover>,
}

/// Summary of moving an application bundle and its verified leftovers to the macOS Trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallResult {
    pub app_trashed: bool,
    pub trashed_paths: Vec<String>,
    pub freed_bytes: u64,
    pub failed: Vec<TrashFailure>,
}

#[derive(Debug, Clone)]
struct AppBundleMetadata {
    display_name: String,
    bundle_id: Option<String>,
    bundle_id_lower: Option<String>,
    version: Option<String>,
    eligible_names_lower: Vec<String>,
}

#[derive(Debug, Clone)]
struct DiscoveredApp {
    canonical_path: PathBuf,
    metadata: AppBundleMetadata,
}

#[derive(Debug, Clone)]
struct SnapshotEntry {
    name: String,
    name_lower: String,
    canonical_path: PathBuf,
}

#[derive(Debug, Clone)]
struct ContainerSnapshot {
    spec: LeftoverContainerSpec,
    canonical_dir: PathBuf,
    entries: Vec<SnapshotEntry>,
}

#[derive(Debug, Clone)]
struct TracedLeftover {
    kind: &'static str,
    rel_dir: &'static str,
    name: String,
    canonical_path: PathBuf,
    canonical_parent: PathBuf,
}

/// Lists user-installed non-Apple, non-Macleaner `.app` bundles with traced leftovers and sizes.
#[must_use]
pub fn list_installed_apps(engine: &RuleEngine) -> Vec<InstalledAppEntry> {
    let home_dir = engine.home_dir();
    let app_dirs = default_user_app_dirs(home_dir);
    let running_cmds = fetch_running_commands();
    list_installed_apps_in(&app_dirs, home_dir, &running_cmds, engine)
}

/// Validates that `candidate` is either an uninstallable user `.app` bundle or a direct child
/// of one of the 10 verified `$HOME/Library/*` leftover containers.
///
/// # Errors
/// Returns an error if the path is relative, malformed, missing, a symlink, SIP/TCC-protected,
/// an Apple/Macleaner bundle, a container root, or outside the allowed uninstaller scope.
pub fn validate_uninstaller_reveal_target(
    candidate: &Path,
    engine: &RuleEngine,
) -> Result<PathBuf, String> {
    let home_dir = engine.home_dir();
    let app_dirs = default_user_app_dirs(home_dir);
    validate_uninstaller_reveal_target_in(candidate, &app_dirs, home_dir, engine)
}

/// Re-validates `app_path`, freshly traces its leftovers, and moves the verified bundle and
/// selected leftovers to the macOS Trash.
#[must_use]
pub fn uninstall_app(
    app_path: &str,
    leftover_paths: &[String],
    engine: &RuleEngine,
) -> UninstallResult {
    let home_dir = engine.home_dir();
    let app_dirs = default_user_app_dirs(home_dir);
    uninstall_app_in(
        app_path,
        leftover_paths,
        &app_dirs,
        home_dir,
        engine,
        |path| trash::delete(path),
    )
}

fn default_user_app_dirs(home_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::with_capacity(2);
    let system_user_apps = Path::new("/Applications");
    if is_real_non_symlink_dir(system_user_apps) {
        if let Ok(canonical) = fs::canonicalize(system_user_apps) {
            dirs.push(canonical);
        }
    }
    if let Ok(canonical_home) = fs::canonicalize(home_dir) {
        if let Some(user_apps) = verified_dir_under_home(&canonical_home, Path::new("Applications"))
        {
            dirs.push(user_apps);
        }
    }
    dirs
}

fn fetch_running_commands() -> Vec<String> {
    match run_command_with_timeout(Path::new("/bin/ps"), &["-axo", "command"], PS_TIMEOUT) {
        Ok(output) if output.success => output
            .stdout
            .lines()
            .skip(1)
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn list_installed_apps_in(
    app_dirs: &[PathBuf],
    home_dir: &Path,
    running_cmds: &[String],
    engine: &RuleEngine,
) -> Vec<InstalledAppEntry> {
    let discovered = discover_user_apps(app_dirs, engine);
    if discovered.is_empty() {
        return Vec::new();
    }

    let library_snapshot = scan_library_containers(home_dir, engine);
    let all_bundle_ids: Vec<String> = discovered
        .iter()
        .filter_map(|app| app.metadata.bundle_id_lower.clone())
        .collect();
    let running_cmds_lower: Vec<String> =
        running_cmds.iter().map(|cmd| cmd.to_lowercase()).collect();

    let mut entries: Vec<InstalledAppEntry> = discovered
        .into_par_iter()
        .map(|app| {
            let app_path_str = app.canonical_path.to_string_lossy().into_owned();
            let app_size_bytes = measure_entry_size(&app.canonical_path);
            let is_running = is_app_running(&app.canonical_path, &running_cmds_lower);

            let mut leftovers: Vec<AppLeftover> =
                trace_app_leftovers(&app.metadata, &library_snapshot, &all_bundle_ids)
                    .into_iter()
                    .map(|traced| {
                        let size_bytes = measure_entry_size(&traced.canonical_path);
                        let path_str = traced.canonical_path.to_string_lossy().into_owned();
                        AppLeftover {
                            id: format!("{}:{path_str}", traced.kind),
                            kind: traced.kind.to_string(),
                            name: traced.name,
                            path: path_str,
                            size_bytes,
                            selected_by_default: traced.kind != "group_containers",
                        }
                    })
                    .collect();

            leftovers.sort_by(|a, b| {
                b.size_bytes
                    .cmp(&a.size_bytes)
                    .then_with(|| a.name.cmp(&b.name))
                    .then_with(|| a.path.cmp(&b.path))
            });

            let leftovers_size_bytes = leftovers
                .iter()
                .map(|item| item.size_bytes)
                .fold(0_u64, u64::saturating_add);
            let total_size_bytes = app_size_bytes.saturating_add(leftovers_size_bytes);

            InstalledAppEntry {
                id: format!("app:{app_path_str}"),
                name: app.metadata.display_name,
                bundle_id: app.metadata.bundle_id,
                version: app.metadata.version,
                app_path: app_path_str,
                app_size_bytes,
                leftovers_size_bytes,
                total_size_bytes,
                is_running,
                leftovers,
            }
        })
        .collect();

    entries.sort_by(|a, b| {
        b.total_size_bytes
            .cmp(&a.total_size_bytes)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.app_path.cmp(&b.app_path))
    });

    entries
}

fn validate_uninstaller_reveal_target_in(
    candidate: &Path,
    app_dirs: &[PathBuf],
    home_dir: &Path,
    engine: &RuleEngine,
) -> Result<PathBuf, String> {
    if candidate.as_os_str().is_empty()
        || !candidate.is_absolute()
        || has_unsafe_raw_path_syntax(candidate)
    {
        return Err("Invalid path: only clean absolute paths are allowed.".to_string());
    }

    let normalized = normalize_path(candidate);
    if engine.is_protected_or_ancestor(&normalized) {
        return Err("Path is protected by system security policy.".to_string());
    }

    let meta = fs::symlink_metadata(&normalized)
        .map_err(|_| "Target item not found on disk.".to_string())?;
    if meta.file_type().is_symlink() {
        return Err("Symlinks are not allowed for safety.".to_string());
    }
    if !meta.file_type().is_dir() && !meta.file_type().is_file() {
        return Err("Target must be a file or directory.".to_string());
    }

    let canonical =
        fs::canonicalize(&normalized).map_err(|_| "Target item not found on disk.".to_string())?;
    if engine.is_protected_or_ancestor(&canonical) {
        return Err("Path is protected by system security policy.".to_string());
    }

    if is_app_bundle_name(&canonical) && meta.file_type().is_dir() {
        if let Ok(app) = validate_app_bundle_in(candidate, app_dirs, engine) {
            return Ok(app.canonical_path);
        }
    }

    let canonical_home =
        fs::canonicalize(home_dir).map_err(|_| "User home directory not found.".to_string())?;
    let normalized_home = normalize_path(home_dir);

    for spec in LEFTOVER_CONTAINERS {
        let Some(verified_container) =
            verified_dir_under_home(&canonical_home, Path::new(spec.rel_dir))
        else {
            continue;
        };
        if paths_equal_platform(&canonical, &verified_container) {
            return Err("Library container roots cannot be targeted directly.".to_string());
        }
        let canonical_parent_matches = canonical
            .parent()
            .is_some_and(|parent| paths_equal_platform(parent, &verified_container));
        if !canonical_parent_matches {
            continue;
        }
        let expected_raw_parent = normalize_path(&normalized_home.join(spec.rel_dir));
        let raw_parent_matches = normalized.parent().is_some_and(|parent| {
            paths_equal_platform(parent, &verified_container)
                || paths_equal_platform(parent, &expected_raw_parent)
        });
        if raw_parent_matches {
            let entry_name_lower = canonical
                .file_name()
                .map(|name| name.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if entry_name_lower.is_empty() || is_excluded_library_entry_name(&entry_name_lower) {
                return Err(
                    "Apple system and Macleaner Library entries cannot be targeted.".to_string(),
                );
            }
            return Ok(canonical);
        }
    }

    Err("Path is outside the allowed uninstaller scope.".to_string())
}

fn uninstall_app_in<F>(
    app_path: &str,
    leftover_paths: &[String],
    app_dirs: &[PathBuf],
    home_dir: &Path,
    engine: &RuleEngine,
    mut trash_fn: F,
) -> UninstallResult
where
    F: FnMut(&Path) -> Result<(), trash::Error>,
{
    let validated_app = match validate_app_bundle_in(Path::new(app_path), app_dirs, engine) {
        Ok(app) => app,
        Err(reason) => {
            return UninstallResult {
                app_trashed: false,
                trashed_paths: Vec::new(),
                freed_bytes: 0,
                failed: vec![TrashFailure {
                    path: app_path.to_string(),
                    reason,
                }],
            };
        }
    };

    let library_snapshot = scan_library_containers(home_dir, engine);
    let all_bundle_ids: Vec<String> = discover_user_apps(app_dirs, engine)
        .into_iter()
        .filter_map(|app| app.metadata.bundle_id_lower)
        .collect();
    let traced_leftovers =
        trace_app_leftovers(&validated_app.metadata, &library_snapshot, &all_bundle_ids);
    let normalized_home = normalize_path(home_dir);

    let mut failed = Vec::new();
    let mut accepted_leftovers: Vec<PathBuf> = Vec::new();

    for raw_path in leftover_paths {
        let candidate = Path::new(raw_path);
        if raw_path.is_empty() || !candidate.is_absolute() || has_unsafe_raw_path_syntax(candidate)
        {
            failed.push(TrashFailure {
                path: raw_path.clone(),
                reason: "Invalid leftover path.".to_string(),
            });
            continue;
        }

        let normalized = normalize_path(candidate);
        if engine.is_protected_or_ancestor(&normalized) {
            failed.push(TrashFailure {
                path: raw_path.clone(),
                reason: "Path is protected by system security policy.".to_string(),
            });
            continue;
        }

        let Ok(meta) = fs::symlink_metadata(&normalized) else {
            failed.push(TrashFailure {
                path: raw_path.clone(),
                reason: "Leftover item not found on disk.".to_string(),
            });
            continue;
        };
        if meta.file_type().is_symlink() {
            failed.push(TrashFailure {
                path: raw_path.clone(),
                reason: "Symlinks cannot be removed for safety.".to_string(),
            });
            continue;
        }

        let Ok(canonical) = fs::canonicalize(&normalized) else {
            failed.push(TrashFailure {
                path: raw_path.clone(),
                reason: "Leftover item not found on disk.".to_string(),
            });
            continue;
        };
        if engine.is_protected_or_ancestor(&canonical) {
            failed.push(TrashFailure {
                path: raw_path.clone(),
                reason: "Path is protected by system security policy.".to_string(),
            });
            continue;
        }

        let matched_traced = traced_leftovers.iter().find(|item| {
            if !paths_equal_platform(&canonical, &item.canonical_path) {
                return false;
            }
            let expected_raw_parent = normalize_path(&normalized_home.join(item.rel_dir));
            normalized.parent().is_some_and(|parent| {
                paths_equal_platform(parent, &item.canonical_parent)
                    || paths_equal_platform(parent, &expected_raw_parent)
            })
        });

        let Some(traced) = matched_traced else {
            failed.push(TrashFailure {
                path: raw_path.clone(),
                reason: "Path is not a verified leftover for this application.".to_string(),
            });
            continue;
        };

        if paths_equal_platform(&traced.canonical_path, &validated_app.canonical_path)
            || accepted_leftovers
                .iter()
                .any(|existing| paths_equal_platform(existing, &traced.canonical_path))
        {
            continue;
        }

        accepted_leftovers.push(traced.canonical_path.clone());
    }

    let app_size = measure_entry_size(&validated_app.canonical_path);
    let measured_leftovers: Vec<(PathBuf, u64)> = accepted_leftovers
        .into_iter()
        .map(|path| {
            let size = measure_entry_size(&path);
            (path, size)
        })
        .collect();

    let app_path_str = validated_app.canonical_path.to_string_lossy().into_owned();
    if let Err(err) = trash_fn(&validated_app.canonical_path) {
        failed.push(TrashFailure {
            path: app_path_str,
            reason: format_app_trash_error(&err),
        });
        return UninstallResult {
            app_trashed: false,
            trashed_paths: Vec::new(),
            freed_bytes: 0,
            failed,
        };
    }

    let mut trashed_paths = vec![app_path_str];
    let mut freed_sizes = vec![app_size];

    for (leftover_path, leftover_size) in measured_leftovers {
        let path_str = leftover_path.to_string_lossy().into_owned();
        match trash_fn(&leftover_path) {
            Ok(()) => {
                trashed_paths.push(path_str);
                freed_sizes.push(leftover_size);
            }
            Err(err) => {
                failed.push(TrashFailure {
                    path: path_str,
                    reason: err.to_string(),
                });
            }
        }
    }

    let freed_bytes = freed_sizes.into_iter().fold(0_u64, u64::saturating_add);

    UninstallResult {
        app_trashed: true,
        trashed_paths,
        freed_bytes,
        failed,
    }
}

fn discover_user_apps(app_dirs: &[PathBuf], engine: &RuleEngine) -> Vec<DiscoveredApp> {
    let self_app = current_exe_app_bundle();
    discover_user_apps_excluding(app_dirs, engine, self_app.as_deref())
}

fn discover_user_apps_excluding(
    app_dirs: &[PathBuf],
    engine: &RuleEngine,
    self_app_bundle: Option<&Path>,
) -> Vec<DiscoveredApp> {
    let mut discovered = Vec::new();
    let mut visited_dirs: HashSet<PathBuf> = HashSet::new();
    let mut seen_apps: Vec<PathBuf> = Vec::new();

    for root in app_dirs {
        if !is_real_non_symlink_dir(root) {
            continue;
        }
        let Ok(canonical_root) = fs::canonicalize(root) else {
            continue;
        };
        scan_app_dir(
            &canonical_root,
            0,
            engine,
            self_app_bundle,
            &mut visited_dirs,
            &mut seen_apps,
            &mut discovered,
        );
    }

    discovered
}

fn scan_app_dir(
    dir: &Path,
    depth: usize,
    engine: &RuleEngine,
    self_app_bundle: Option<&Path>,
    visited_dirs: &mut HashSet<PathBuf>,
    seen_apps: &mut Vec<PathBuf>,
    out: &mut Vec<DiscoveredApp>,
) {
    if depth >= MAX_USER_APP_DEPTH {
        return;
    }
    let Ok(canonical_dir) = fs::canonicalize(dir) else {
        return;
    };
    if !visited_dirs.insert(canonical_dir) {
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
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            continue;
        }
        if engine.is_protected_or_ancestor(&path) {
            continue;
        }

        let Ok(canonical_path) = fs::canonicalize(&path) else {
            continue;
        };
        if engine.is_protected_or_ancestor(&canonical_path) {
            continue;
        }

        if is_app_bundle_name(&canonical_path) {
            if self_app_bundle
                .is_some_and(|self_app| paths_equal_platform(&canonical_path, self_app))
            {
                continue;
            }
            if seen_apps
                .iter()
                .any(|existing| paths_equal_platform(existing, &canonical_path))
            {
                continue;
            }
            let Some(metadata) = read_app_metadata(&canonical_path) else {
                continue;
            };
            if is_excluded_bundle_id(metadata.bundle_id.as_deref()) {
                continue;
            }
            seen_apps.push(canonical_path.clone());
            out.push(DiscoveredApp {
                canonical_path,
                metadata,
            });
            continue;
        }

        let next_depth = depth + 1;
        if next_depth < MAX_USER_APP_DEPTH {
            scan_app_dir(
                &canonical_path,
                next_depth,
                engine,
                self_app_bundle,
                visited_dirs,
                seen_apps,
                out,
            );
        }
    }
}

fn validate_app_bundle_in(
    candidate: &Path,
    app_dirs: &[PathBuf],
    engine: &RuleEngine,
) -> Result<DiscoveredApp, String> {
    let self_app = current_exe_app_bundle();
    validate_app_bundle_excluding(candidate, app_dirs, engine, self_app.as_deref())
}

fn validate_app_bundle_excluding(
    candidate: &Path,
    app_dirs: &[PathBuf],
    engine: &RuleEngine,
    self_app_bundle: Option<&Path>,
) -> Result<DiscoveredApp, String> {
    if candidate.as_os_str().is_empty()
        || !candidate.is_absolute()
        || has_unsafe_raw_path_syntax(candidate)
    {
        return Err("Invalid app path: only clean absolute paths are allowed.".to_string());
    }

    let normalized = normalize_path(candidate);
    if engine.is_protected_or_ancestor(&normalized) {
        return Err("Path is protected by system security policy.".to_string());
    }

    let meta = fs::symlink_metadata(&normalized)
        .map_err(|_| "Application bundle not found on disk.".to_string())?;
    if meta.file_type().is_symlink() {
        return Err("Symlinked applications cannot be targeted for safety.".to_string());
    }
    if !meta.file_type().is_dir() || !is_app_bundle_name(&normalized) {
        return Err("Target path must be a .app bundle directory.".to_string());
    }

    let canonical = fs::canonicalize(&normalized)
        .map_err(|_| "Application bundle not found on disk.".to_string())?;
    if engine.is_protected_or_ancestor(&canonical) {
        return Err("Path is protected by system security policy.".to_string());
    }
    if !is_app_bundle_name(&canonical) {
        return Err("Target path must be a .app bundle directory.".to_string());
    }
    if self_app_bundle.is_some_and(|self_app| paths_equal_platform(&canonical, self_app)) {
        return Err("Apple system and Macleaner applications cannot be uninstalled.".to_string());
    }

    let mut matched_root = false;
    for raw_root in app_dirs {
        if !is_real_non_symlink_dir(raw_root) {
            continue;
        }
        let Ok(canonical_root) = fs::canonicalize(raw_root) else {
            continue;
        };
        let normalized_root = normalize_path(raw_root);
        let rel = strip_prefix_platform(&normalized, &normalized_root)
            .or_else(|| strip_prefix_platform(&normalized, &canonical_root));
        if let Some(rel_path) = rel {
            if verify_app_relative_path(&canonical_root, &rel_path, &canonical) {
                matched_root = true;
                break;
            }
        }
    }

    if !matched_root {
        return Err(
            "Application must reside inside /Applications or ~/Applications (up to depth 2)."
                .to_string(),
        );
    }

    let Some(metadata) = read_app_metadata(&canonical) else {
        return Err("Application bundle is missing a valid Contents/Info.plist.".to_string());
    };
    if is_excluded_bundle_id(metadata.bundle_id.as_deref()) {
        return Err("Apple system and Macleaner applications cannot be uninstalled.".to_string());
    }

    Ok(DiscoveredApp {
        canonical_path: canonical,
        metadata,
    })
}

fn verify_app_relative_path(
    canonical_root: &Path,
    rel_path: &Path,
    expected_canonical: &Path,
) -> bool {
    let mut normal_parts = Vec::new();
    for component in rel_path.components() {
        match component {
            Component::Normal(part) => normal_parts.push(part),
            _ => return false,
        }
    }

    if normal_parts.is_empty() || normal_parts.len() > MAX_USER_APP_DEPTH {
        return false;
    }

    let mut current = canonical_root.to_path_buf();
    let last_idx = normal_parts.len() - 1;
    for (idx, part) in normal_parts.into_iter().enumerate() {
        current.push(part);
        let Ok(meta) = fs::symlink_metadata(&current) else {
            return false;
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            return false;
        }
        if idx < last_idx && is_app_bundle_name(&current) {
            return false;
        }
    }

    let walked = normalize_path(&current);
    paths_equal_platform(&walked, expected_canonical)
}

fn read_app_metadata(canonical_app_path: &Path) -> Option<AppBundleMetadata> {
    let contents_dir = canonical_app_path.join("Contents");
    if !is_real_non_symlink_dir(&contents_dir) {
        return None;
    }

    let info_plist = contents_dir.join("Info.plist");
    let info_is_regular_file = fs::symlink_metadata(&info_plist)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.file_type().is_file());
    if !info_is_regular_file {
        return None;
    }

    let value = plist::Value::from_file(&info_plist).ok()?;
    let dict = value.as_dictionary()?;

    let bundle_id = read_plist_string(dict, "CFBundleIdentifier");
    let display_name_plist = read_plist_string(dict, "CFBundleDisplayName");
    let bundle_name = read_plist_string(dict, "CFBundleName");
    let version = read_plist_string(dict, "CFBundleShortVersionString");

    let file_stem = canonical_app_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let display_name = display_name_plist
        .clone()
        .or_else(|| bundle_name.clone())
        .or_else(|| file_stem.clone())
        .unwrap_or_else(|| {
            canonical_app_path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
        });

    let mut eligible_names_lower = Vec::new();
    for candidate_name in [
        Some(display_name.as_str()),
        display_name_plist.as_deref(),
        bundle_name.as_deref(),
        file_stem.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if is_eligible_app_name(candidate_name) {
            let lower = candidate_name.trim().to_lowercase();
            if !eligible_names_lower.contains(&lower) {
                eligible_names_lower.push(lower);
            }
        }
    }

    let bundle_id_lower = bundle_id.as_deref().map(str::to_lowercase);

    Some(AppBundleMetadata {
        display_name,
        bundle_id,
        bundle_id_lower,
        version,
        eligible_names_lower,
    })
}

fn read_plist_string(dict: &plist::Dictionary, key: &str) -> Option<String> {
    dict.get(key)
        .and_then(plist::Value::as_string)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn scan_library_containers(home_dir: &Path, engine: &RuleEngine) -> Vec<ContainerSnapshot> {
    let Ok(canonical_home) = fs::canonicalize(home_dir) else {
        return Vec::new();
    };

    let mut snapshots = Vec::with_capacity(LEFTOVER_CONTAINERS.len());

    for &spec in LEFTOVER_CONTAINERS {
        let Some(canonical_dir) = verified_dir_under_home(&canonical_home, Path::new(spec.rel_dir))
        else {
            continue;
        };

        let Ok(read_dir) = fs::read_dir(&canonical_dir) else {
            continue;
        };

        let mut entries = Vec::new();
        for entry_result in read_dir {
            let Ok(entry) = entry_result else {
                continue;
            };
            let entry_path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&entry_path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if !meta.file_type().is_dir() && !meta.file_type().is_file() {
                continue;
            }
            if engine.is_protected_or_ancestor(&entry_path) {
                continue;
            }

            let Ok(canonical_path) = fs::canonicalize(&entry_path) else {
                continue;
            };
            if engine.is_protected_or_ancestor(&canonical_path) {
                continue;
            }
            if !canonical_path
                .parent()
                .is_some_and(|parent| paths_equal_platform(parent, &canonical_dir))
            {
                continue;
            }

            let name = entry.file_name().to_string_lossy().into_owned();
            if name.is_empty() {
                continue;
            }
            let name_lower = name.to_lowercase();
            if is_excluded_library_entry_name(&name_lower) {
                continue;
            }
            entries.push(SnapshotEntry {
                name,
                name_lower,
                canonical_path,
            });
        }

        snapshots.push(ContainerSnapshot {
            spec,
            canonical_dir,
            entries,
        });
    }

    snapshots
}

fn trace_app_leftovers(
    metadata: &AppBundleMetadata,
    library_snapshot: &[ContainerSnapshot],
    all_bundle_ids: &[String],
) -> Vec<TracedLeftover> {
    let mut results = Vec::new();

    for container in library_snapshot {
        for entry in &container.entries {
            if entry_matches_rule(
                container.spec.rule,
                &entry.name_lower,
                metadata.bundle_id_lower.as_deref(),
                &metadata.eligible_names_lower,
                all_bundle_ids,
            ) {
                results.push(TracedLeftover {
                    kind: container.spec.kind,
                    rel_dir: container.spec.rel_dir,
                    name: entry.name.clone(),
                    canonical_path: entry.canonical_path.clone(),
                    canonical_parent: container.canonical_dir.clone(),
                });
            }
        }
    }

    results
}

fn entry_matches_rule(
    rule: LeftoverMatchRule,
    entry_lower: &str,
    bundle_id_lower: Option<&str>,
    eligible_names_lower: &[String],
    all_bundle_ids: &[String],
) -> bool {
    match rule {
        LeftoverMatchRule::BundleIdOrAppName => {
            if bundle_id_lower.is_some_and(|bid| entry_lower == bid) {
                return true;
            }
            eligible_names_lower
                .iter()
                .any(|app_name| app_name == entry_lower)
        }
        LeftoverMatchRule::BundleIdExact => bundle_id_lower.is_some_and(|bid| entry_lower == bid),
        LeftoverMatchRule::BundleIdPlist => bundle_id_lower.is_some_and(|bid| {
            matches_plist_for_bundle_id(entry_lower, bid)
                && !all_bundle_ids.iter().any(|other| {
                    other.len() > bid.len() && matches_plist_for_bundle_id(entry_lower, other)
                })
        }),
        LeftoverMatchRule::GroupContainer => bundle_id_lower.is_some_and(|bid| {
            matches_group_container(entry_lower, bid)
                && !all_bundle_ids.iter().any(|other| {
                    other.len() > bid.len() && matches_group_container(entry_lower, other)
                })
        }),
        LeftoverMatchRule::SavedState => {
            bundle_id_lower.is_some_and(|bid| entry_lower.strip_suffix(".savedstate") == Some(bid))
        }
        LeftoverMatchRule::HttpStorage => bundle_id_lower.is_some_and(|bid| {
            entry_lower == bid || entry_lower.strip_suffix(".binarycookies") == Some(bid)
        }),
    }
}

fn matches_plist_for_bundle_id(entry_lower: &str, bid_lower: &str) -> bool {
    if bid_lower.is_empty() {
        return false;
    }
    let Some(stem) = entry_lower.strip_suffix(".plist") else {
        return false;
    };
    if stem == bid_lower {
        return true;
    }
    if bid_lower.matches('.').count() < 2 {
        return false;
    }
    stem.strip_prefix(bid_lower)
        .is_some_and(|rest| rest.starts_with('.') && rest.len() > 1 && !rest[1..].starts_with('.'))
}

fn is_valid_group_team_id(team_id: &str) -> bool {
    team_id == "group"
        || (team_id.len() == 10 && team_id.chars().all(|c| c.is_ascii_alphanumeric()))
}

fn matches_group_container(entry_lower: &str, bid_lower: &str) -> bool {
    if bid_lower.is_empty() || !bid_lower.contains('.') {
        return false;
    }
    if entry_lower == bid_lower {
        return true;
    }
    let Some(prefix) = entry_lower.strip_suffix(bid_lower) else {
        return false;
    };
    let Some(team_id) = prefix.strip_suffix('.') else {
        return false;
    };
    is_valid_group_team_id(team_id)
}

fn is_app_running(canonical_app_path: &Path, running_cmds_lower: &[String]) -> bool {
    if running_cmds_lower.is_empty() {
        return false;
    }
    let base = canonical_app_path
        .to_string_lossy()
        .trim_end_matches('/')
        .to_lowercase();
    let prefix = format!("{base}/contents/");
    running_cmds_lower.iter().any(|cmd| {
        cmd.trim_start()
            .trim_start_matches(['"', '\''])
            .starts_with(&prefix)
    })
}

fn measure_entry_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.file_type().is_file() {
        return effective_file_size(&meta);
    }
    if meta.file_type().is_dir() {
        return dir_disk_size(path);
    }
    0
}

fn is_real_non_symlink_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.file_type().is_dir())
}

fn is_app_bundle_name(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

fn enclosing_app_bundle(exe_path: &Path) -> Option<PathBuf> {
    let canonical = fs::canonicalize(exe_path).unwrap_or_else(|_| normalize_path(exe_path));
    canonical
        .ancestors()
        .filter(|ancestor| is_app_bundle_name(ancestor))
        .last()
        .map(Path::to_path_buf)
}

fn current_exe_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    enclosing_app_bundle(&exe)
}

fn is_excluded_library_entry_name(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "com.apple" | "group.com.apple" | "com.macleaner" | "group.com.macleaner"
    ) || name_lower.starts_with("com.apple.")
        || name_lower.starts_with("group.com.apple.")
        || name_lower.starts_with("com.macleaner.")
        || name_lower.starts_with("group.com.macleaner.")
        || name_lower.split_once('.').is_some_and(|(team, rest)| {
            is_valid_group_team_id(team)
                && (rest == "com.apple"
                    || rest.starts_with("com.apple.")
                    || rest == "com.macleaner"
                    || rest.starts_with("com.macleaner."))
        })
}

fn is_excluded_bundle_id(bundle_id: Option<&str>) -> bool {
    let Some(id) = bundle_id else {
        return false;
    };
    let lower = id.to_lowercase();
    lower.starts_with("com.apple.")
        || lower == "com.apple"
        || lower.starts_with("com.macleaner.")
        || lower == "com.macleaner"
}

fn is_eligible_app_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.chars().count() < MIN_APP_NAME_MATCH_LEN {
        return false;
    }
    let lower = trimmed.to_lowercase();
    !GENERIC_APP_NAMES.contains(&lower.as_str()) && !is_excluded_library_entry_name(&lower)
}

fn strip_prefix_platform(path: &Path, prefix: &Path) -> Option<PathBuf> {
    if !path_starts_with_platform(path, prefix) {
        return None;
    }
    let prefix_len = prefix.components().count();
    let mut remainder = PathBuf::new();
    for component in path.components().skip(prefix_len) {
        remainder.push(component.as_os_str());
    }
    Some(remainder)
}

fn is_permission_denied_trash_error(err: &trash::Error) -> bool {
    match err {
        trash::Error::CouldNotAccess { .. } => true,
        trash::Error::Os { code, description } => {
            *code == 1 || *code == 13 || mentions_permission_denied(description)
        }
        trash::Error::Unknown { description } => mentions_permission_denied(description),
        _ => mentions_permission_denied(&err.to_string()),
    }
}

fn mentions_permission_denied(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("permission")
        || lower.contains("denied")
        || lower.contains("not permitted")
        || lower.contains("not authorized")
        || lower.contains("privilege")
        || lower.contains("administrator")
        || lower.contains("authentication")
        || lower.contains("-5000")
        || lower.contains("-10004")
}

fn format_app_trash_error(err: &trash::Error) -> String {
    if is_permission_denied_trash_error(err) {
        return ADMIN_PERMISSION_ERROR.to_string();
    }
    err.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    const MINIMAL_RULES_TOML: &str = r#"
[protected]
sip_prefixes = ["/System", "/usr", "/bin", "/sbin"]
tcc_user_paths = ["~/Library/Mail", "~/Library/Messages", "~/Library/Safari"]
"#;

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempFixture {
        root: PathBuf,
        apps_dir: PathBuf,
        home_dir: PathBuf,
    }

    impl TempFixture {
        fn new(label: &str) -> Self {
            let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock after epoch")
                .as_nanos();
            let root = std::env::temp_dir().join(format!(
                "macleaner_uninstaller_{label}_{}_{seq}_{nanos}",
                std::process::id()
            ));
            let apps_dir = root.join("Applications");
            let home_dir = root.join("Home");
            fs::create_dir_all(&apps_dir).expect("create apps dir");
            fs::create_dir_all(home_dir.join("Library")).expect("create home Library dir");
            Self {
                root,
                apps_dir,
                home_dir,
            }
        }

        fn engine(&self) -> RuleEngine {
            RuleEngine::from_toml_str(MINIMAL_RULES_TOML, &self.home_dir)
                .expect("parse minimal rules")
        }

        fn write_app(
            &self,
            rel_app_path: &str,
            bundle_id: &str,
            bundle_name: &str,
            display_name: &str,
            version: &str,
            payload_bytes: usize,
        ) -> PathBuf {
            let app_path = self.apps_dir.join(rel_app_path);
            let contents = app_path.join("Contents");
            let macos = contents.join("MacOS");
            fs::create_dir_all(&macos).expect("create app Contents/MacOS");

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
    <key>CFBundleShortVersionString</key>
    <string>{version}</string>
</dict>
</plist>
"#
            );
            fs::write(contents.join("Info.plist"), xml).expect("write Info.plist");
            fs::write(macos.join(bundle_name), vec![b'A'; payload_bytes])
                .expect("write app binary payload");
            fs::canonicalize(&app_path).expect("canonicalize created app")
        }

        fn write_library_file(&self, rel_path: &str, size: usize) -> PathBuf {
            let full = self.home_dir.join(rel_path);
            if let Some(parent) = full.parent() {
                fs::create_dir_all(parent).expect("create parent dir");
            }
            fs::write(&full, vec![b'X'; size]).expect("write library file");
            fs::canonicalize(&full).expect("canonicalize library file")
        }

        fn write_library_dir_file(&self, rel_dir: &str, file_name: &str, size: usize) -> PathBuf {
            let dir = self.home_dir.join(rel_dir);
            fs::create_dir_all(&dir).expect("create library dir");
            fs::write(dir.join(file_name), vec![b'D'; size]).expect("write file inside dir");
            fs::canonicalize(&dir).expect("canonicalize library dir")
        }
    }

    impl Drop for TempFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn parses_info_plist_and_traces_all_ten_leftover_kinds() {
        let fx = TempFixture::new("all_ten");
        let engine = fx.engine();

        let app_path = fx.write_app(
            "AcmeStudio.app",
            "com.acme.studio",
            "AcmeStudio",
            "Acme Studio",
            "2.4.1",
            4096,
        );

        fx.write_library_dir_file(
            "Library/Application Support/com.acme.studio",
            "db.bin",
            2048,
        );
        fx.write_library_dir_file("Library/Caches/com.acme.studio", "cache.bin", 3072);
        fx.write_library_file("Library/Preferences/com.acme.studio.plist", 512);
        fx.write_library_file("Library/Preferences/com.acme.studio.helper.plist", 256);
        fx.write_library_dir_file("Library/Containers/com.acme.studio", "data.bin", 1024);
        fx.write_library_dir_file(
            "Library/Group Containers/UBF8T346G9.com.acme.studio",
            "shared.bin",
            1536,
        );
        fx.write_library_dir_file("Library/Logs/Acme Studio", "app.log", 768);
        fx.write_library_dir_file(
            "Library/Saved Application State/com.acme.studio.savedState",
            "windows.plist",
            640,
        );
        fx.write_library_file("Library/LaunchAgents/com.acme.studio.updater.plist", 384);
        fx.write_library_file("Library/HTTPStorages/com.acme.studio.binarycookies", 896);
        fx.write_library_dir_file("Library/WebKit/com.acme.studio", "storage.db", 1280);

        let apps = list_installed_apps_in(
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &[],
            &engine,
        );
        assert_eq!(apps.len(), 1, "expected exactly 1 installed app");

        let app = &apps[0];
        assert_eq!(app.name, "Acme Studio");
        assert_eq!(app.bundle_id.as_deref(), Some("com.acme.studio"));
        assert_eq!(app.version.as_deref(), Some("2.4.1"));
        assert_eq!(PathBuf::from(&app.app_path), app_path);
        assert!(!app.is_running);
        assert!(app.app_size_bytes >= 4096);
        assert_eq!(
            app.total_size_bytes,
            app.app_size_bytes + app.leftovers_size_bytes
        );

        let mut counts_by_kind: HashMap<&str, usize> = HashMap::new();
        for leftover in &app.leftovers {
            if leftover.kind == "group_containers" {
                assert!(
                    !leftover.selected_by_default,
                    "group_containers leftovers must default to unselected"
                );
            } else {
                assert!(leftover.selected_by_default);
            }
            *counts_by_kind.entry(leftover.kind.as_str()).or_insert(0) += 1;
        }

        let expected_kinds = [
            ("app_support", 1),
            ("caches", 1),
            ("preferences", 2),
            ("containers", 1),
            ("group_containers", 1),
            ("logs", 1),
            ("saved_state", 1),
            ("launch_agents", 1),
            ("http_storages", 1),
            ("webkit", 1),
        ];
        for (kind, expected_count) in expected_kinds {
            assert_eq!(
                counts_by_kind.get(kind).copied().unwrap_or(0),
                expected_count,
                "unexpected leftover count for kind {kind}"
            );
        }

        for window in app.leftovers.windows(2) {
            assert!(
                window[0].size_bytes >= window[1].size_bytes,
                "leftovers must be sorted by size_bytes desc"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn excludes_apple_macleaner_symlinks_and_depth_gt_two() {
        let fx = TempFixture::new("exclusions");
        let engine = fx.engine();

        fx.write_app(
            "Safari.app",
            "com.apple.Safari",
            "Safari",
            "Safari",
            "18.0",
            1024,
        );
        fx.write_app(
            "Macleaner.app",
            "com.macleaner.app",
            "Macleaner",
            "Macleaner",
            "0.4.0",
            1024,
        );
        let valid_depth_two = fx.write_app(
            "Utilities/ValidTool.app",
            "io.vendor.validtool",
            "ValidTool",
            "Valid Tool",
            "1.0.0",
            2048,
        );
        fx.write_app(
            "Level1/Level2/TooDeep.app",
            "io.vendor.toodeep",
            "TooDeep",
            "Too Deep",
            "1.0.0",
            1024,
        );

        let external_app = fx.root.join("External/Symlinked.app");
        fs::create_dir_all(external_app.join("Contents")).expect("create external app");
        std::os::unix::fs::symlink(&external_app, fx.apps_dir.join("Symlinked.app"))
            .expect("create app symlink");

        let external_dir = fx.root.join("ExternalFolder");
        fs::create_dir_all(external_dir.join("Hidden.app/Contents"))
            .expect("create external folder app");
        std::os::unix::fs::symlink(&external_dir, fx.apps_dir.join("LinkedSubDir"))
            .expect("create subdir symlink");

        let outside_target = fx.root.join("OutsideSecret");
        fs::create_dir_all(&outside_target).expect("create outside dir");
        fs::write(outside_target.join("secret.txt"), b"secret").expect("write secret");
        fs::create_dir_all(fx.home_dir.join("Library/Caches")).expect("create caches");
        std::os::unix::fs::symlink(
            &outside_target,
            fx.home_dir.join("Library/Caches/io.vendor.validtool"),
        )
        .expect("create leftover symlink");
        std::os::unix::fs::symlink(&outside_target, fx.home_dir.join("Library/WebKit"))
            .expect("create symlinked WebKit container");

        let apps = list_installed_apps_in(
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &[],
            &engine,
        );
        assert_eq!(apps.len(), 1, "only valid depth-2 app should be listed");
        assert_eq!(PathBuf::from(&apps[0].app_path), valid_depth_two);
        assert!(
            apps[0].leftovers.is_empty(),
            "symlinked leftovers and symlinked Library containers must be ignored"
        );
    }

    #[test]
    fn strict_matching_rejects_prefix_collisions_and_generic_app_names() {
        let fx = TempFixture::new("strict_match");
        let engine = fx.engine();

        fx.write_app("Foo.app", "com.vendor.foo", "Foo", "Foo", "1.0", 1024);
        fx.write_app("Pro.app", "com.vendor.pro", "Pro", "Pro", "1.0", 1024);
        fx.write_app("Go.app", "com.vendor.go", "Go", "Go", "1.0", 1024);

        // Unrelated prefix collisions that must NOT match com.vendor.foo
        fx.write_library_file("Library/Preferences/com.vendor.foobar.plist", 256);
        fx.write_library_file("Library/Preferences/com.vendor.foo2.plist", 256);
        fx.write_library_file("Library/Preferences/com.vendor.foo..plist", 256);
        fx.write_library_file("Library/Preferences/Foo.plist", 256);
        fx.write_library_file("Library/LaunchAgents/com.vendor.foobar.plist", 256);
        fx.write_library_dir_file("Library/Caches/com.vendor.foobar", "a.bin", 256);
        fx.write_library_dir_file("Library/Application Support/com.vendor.foo2", "a.bin", 256);
        fx.write_library_dir_file("Library/Containers/com.vendor.foobar", "a.bin", 256);
        fx.write_library_dir_file(
            "Library/Group Containers/TEAM1.com.vendor.foobar",
            "a.bin",
            256,
        );
        fx.write_library_dir_file(
            "Library/Group Containers/bad-team.com.vendor.foo",
            "a.bin",
            256,
        );
        fx.write_library_dir_file("Library/Group Containers/a.b.com.vendor.foo", "a.bin", 256);
        fx.write_library_dir_file(
            "Library/Saved Application State/com.vendor.foobar.savedState",
            "a.bin",
            256,
        );
        fx.write_library_file("Library/HTTPStorages/com.vendor.foobar.binarycookies", 256);
        fx.write_library_dir_file("Library/WebKit/com.vendor.foobar", "a.bin", 256);

        // Generic ("Pro") and short (< 3 chars: "Go") plain app-name folders must NOT match
        fx.write_library_dir_file("Library/Application Support/Pro", "a.bin", 256);
        fx.write_library_dir_file("Library/Caches/Pro", "a.bin", 256);
        fx.write_library_dir_file("Library/Logs/Pro", "a.bin", 256);
        fx.write_library_dir_file("Library/Application Support/Go", "a.bin", 256);
        fx.write_library_dir_file("Library/Caches/Go", "a.bin", 256);

        let apps = list_installed_apps_in(
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &[],
            &engine,
        );
        assert_eq!(apps.len(), 3);
        for app in &apps {
            assert!(
                app.leftovers.is_empty(),
                "app {} ({:?}) should have zero false-positive leftovers, got: {:?}",
                app.name,
                app.bundle_id,
                app.leftovers
            );
        }
    }

    #[test]
    fn detects_running_apps_from_macos_executable_path() {
        let fx = TempFixture::new("running");
        let engine = fx.engine();

        let foo_path = fx.write_app("Foo.app", "com.vendor.foo", "Foo", "Foo", "1.0", 512);
        let foobar_path = fx.write_app(
            "FooBar.app",
            "com.vendor.foobar",
            "FooBar",
            "FooBar",
            "1.0",
            512,
        );
        let idle_path = fx.write_app("Idle.app", "com.vendor.idle", "Idle", "Idle", "1.0", 512);

        let running_cmds = vec![
            format!("{}/CONTENTS/MACOS/Foo --background", foo_path.display()),
            format!("/usr/bin/grep {}/Contents/MacOS/Idle", idle_path.display()),
        ];

        let apps = list_installed_apps_in(
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &running_cmds,
            &engine,
        );
        let by_path: HashMap<PathBuf, bool> = apps
            .into_iter()
            .map(|entry| (PathBuf::from(entry.app_path), entry.is_running))
            .collect();

        assert_eq!(by_path.get(&foo_path), Some(&true));
        assert_eq!(by_path.get(&foobar_path), Some(&false));
        assert_eq!(by_path.get(&idle_path), Some(&false));
    }

    #[test]
    fn uninstall_app_trashes_verified_targets_and_rejects_injected_paths() {
        let fx = TempFixture::new("uninstall_ok");
        let engine = fx.engine();

        let app_path = fx.write_app(
            "Alpha.app",
            "com.vendor.alpha",
            "Alpha",
            "Alpha",
            "1.2.0",
            2048,
        );
        let cache_dir = fx.write_library_dir_file("Library/Caches/com.vendor.alpha", "c.bin", 1024);
        let plist_file = fx.write_library_file("Library/Preferences/com.vendor.alpha.plist", 512);

        let other_cache =
            fx.write_library_dir_file("Library/Caches/com.other.app", "other.bin", 1024);
        let secret_file = fx.write_library_file("Documents/secret.txt", 256);

        let expected_freed = measure_entry_size(&app_path)
            + measure_entry_size(&cache_dir)
            + measure_entry_size(&plist_file);

        let requested_leftovers = vec![
            cache_dir.to_string_lossy().into_owned(),
            cache_dir.to_string_lossy().into_owned(), // duplicate should be deduplicated
            plist_file.to_string_lossy().into_owned(),
            other_cache.to_string_lossy().into_owned(),
            secret_file.to_string_lossy().into_owned(),
            format!("{}/../Documents/secret.txt", cache_dir.display()),
        ];

        let mut trashed_calls: Vec<PathBuf> = Vec::new();
        let result = uninstall_app_in(
            app_path.to_string_lossy().as_ref(),
            &requested_leftovers,
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &engine,
            |path| {
                trashed_calls.push(path.to_path_buf());
                Ok(())
            },
        );

        assert!(result.app_trashed);
        assert_eq!(result.freed_bytes, expected_freed);
        assert_eq!(trashed_calls.len(), 3, "only app + 2 verified leftovers");
        assert!(trashed_calls.contains(&app_path));
        assert!(trashed_calls.contains(&cache_dir));
        assert!(trashed_calls.contains(&plist_file));
        assert!(!trashed_calls.contains(&other_cache));
        assert!(!trashed_calls.contains(&secret_file));
        assert_eq!(
            result.failed.len(),
            3,
            "injected paths must be recorded as failures"
        );
    }

    #[test]
    fn uninstall_app_rejects_invalid_app_without_touching_leftovers() {
        let fx = TempFixture::new("uninstall_reject");
        let engine = fx.engine();

        let apple_app = fx.write_app(
            "Notes.app",
            "com.apple.Notes",
            "Notes",
            "Notes",
            "4.0",
            1024,
        );
        let leftover = fx.write_library_dir_file("Library/Caches/com.apple.Notes", "x.bin", 512);

        let mut trashed_calls: Vec<PathBuf> = Vec::new();
        let result = uninstall_app_in(
            apple_app.to_string_lossy().as_ref(),
            &[leftover.to_string_lossy().into_owned()],
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &engine,
            |path| {
                trashed_calls.push(path.to_path_buf());
                Ok(())
            },
        );

        assert!(!result.app_trashed);
        assert!(result.trashed_paths.is_empty());
        assert_eq!(result.freed_bytes, 0);
        assert_eq!(result.failed.len(), 1);
        assert!(
            trashed_calls.is_empty(),
            "trash_fn must never be invoked when app_path is invalid"
        );
    }

    #[test]
    fn uninstall_app_reports_actionable_permission_denied_message() {
        let fx = TempFixture::new("uninstall_perm");
        let engine = fx.engine();

        let app_path = fx.write_app(
            "AdminApp.app",
            "com.vendor.adminapp",
            "AdminApp",
            "AdminApp",
            "1.0",
            1024,
        );
        let cache_dir =
            fx.write_library_dir_file("Library/Caches/com.vendor.adminapp", "c.bin", 512);

        let mut trashed_calls: Vec<PathBuf> = Vec::new();
        let result = uninstall_app_in(
            app_path.to_string_lossy().as_ref(),
            &[cache_dir.to_string_lossy().into_owned()],
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &engine,
            |path| {
                trashed_calls.push(path.to_path_buf());
                if paths_equal_platform(path, &app_path) {
                    Err(trash::Error::Os {
                        code: 13,
                        description: "Permission denied".to_string(),
                    })
                } else {
                    Ok(())
                }
            },
        );

        assert!(!result.app_trashed);
        assert!(
            result.trashed_paths.is_empty(),
            "leftovers must not be trashed when .app trashing fails"
        );
        assert_eq!(result.freed_bytes, 0);
        assert_eq!(trashed_calls, vec![app_path]);
        assert_eq!(result.failed.len(), 1);
        assert_eq!(result.failed[0].reason, ADMIN_PERMISSION_ERROR);
    }

    #[cfg(unix)]
    #[test]
    fn validate_uninstaller_reveal_target_enforces_scope_and_blocks_symlinks() {
        let fx = TempFixture::new("reveal");
        let engine = fx.engine();

        let valid_app = fx.write_app(
            "Utilities/RevealMe.app",
            "com.vendor.revealme",
            "RevealMe",
            "RevealMe",
            "1.0",
            512,
        );
        let apple_app = fx.write_app(
            "Safari.app",
            "com.apple.Safari",
            "Safari",
            "Safari",
            "18.0",
            512,
        );
        let valid_leftover =
            fx.write_library_dir_file("Library/Caches/com.vendor.revealme", "nested.bin", 128);
        let nested_file = valid_leftover.join("nested.bin");
        let secret_file = fx.write_library_file("Documents/private.txt", 128);
        let caches_root = fx.home_dir.join("Library/Caches");

        let symlink_leftover = caches_root.join("linked_secret");
        std::os::unix::fs::symlink(&secret_file, &symlink_leftover)
            .expect("create symlink leftover");

        assert_eq!(
            validate_uninstaller_reveal_target_in(
                &valid_app,
                std::slice::from_ref(&fx.apps_dir),
                &fx.home_dir,
                &engine
            ),
            Ok(valid_app)
        );
        assert_eq!(
            validate_uninstaller_reveal_target_in(
                &valid_leftover,
                std::slice::from_ref(&fx.apps_dir),
                &fx.home_dir,
                &engine
            ),
            Ok(valid_leftover)
        );
        assert!(validate_uninstaller_reveal_target_in(
            &apple_app,
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &engine
        )
        .is_err());
        assert!(validate_uninstaller_reveal_target_in(
            &caches_root,
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &engine
        )
        .is_err());
        assert!(validate_uninstaller_reveal_target_in(
            &nested_file,
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &engine
        )
        .is_err());
        assert!(validate_uninstaller_reveal_target_in(
            &symlink_leftover,
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &engine
        )
        .is_err());
        assert!(validate_uninstaller_reveal_target_in(
            &secret_file,
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &engine
        )
        .is_err());
        assert!(validate_uninstaller_reveal_target_in(
            Path::new("relative/path"),
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &engine
        )
        .is_err());
    }

    #[test]
    fn sibling_channel_bundle_id_does_not_steal_longer_installed_app_plists() {
        let fx = TempFixture::new("sibling_channel");
        let engine = fx.engine();

        let chrome_path = fx.write_app(
            "Google Chrome.app",
            "com.google.Chrome",
            "Chrome",
            "Google Chrome",
            "130.0",
            2048,
        );
        let canary_path = fx.write_app(
            "Google Chrome Canary.app",
            "com.google.Chrome.canary",
            "ChromeCanary",
            "Google Chrome Canary",
            "132.0",
            2048,
        );

        let chrome_plist =
            fx.write_library_file("Library/Preferences/com.google.Chrome.plist", 256);
        let chrome_helper_plist =
            fx.write_library_file("Library/Preferences/com.google.Chrome.helper.plist", 256);
        let canary_plist =
            fx.write_library_file("Library/Preferences/com.google.Chrome.canary.plist", 256);
        let canary_helper_plist = fx.write_library_file(
            "Library/Preferences/com.google.Chrome.canary.helper.plist",
            256,
        );
        let canary_agent =
            fx.write_library_file("Library/LaunchAgents/com.google.Chrome.canary.plist", 256);

        let apps = list_installed_apps_in(
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &[],
            &engine,
        );
        assert_eq!(apps.len(), 2);

        let chrome = apps
            .iter()
            .find(|a| Path::new(&a.app_path) == chrome_path)
            .expect("chrome present");
        let canary = apps
            .iter()
            .find(|a| Path::new(&a.app_path) == canary_path)
            .expect("canary present");

        let chrome_paths: Vec<PathBuf> = chrome
            .leftovers
            .iter()
            .map(|l| PathBuf::from(&l.path))
            .collect();
        let canary_paths: Vec<PathBuf> = canary
            .leftovers
            .iter()
            .map(|l| PathBuf::from(&l.path))
            .collect();

        assert!(chrome_paths.contains(&chrome_plist));
        assert!(chrome_paths.contains(&chrome_helper_plist));
        assert!(!chrome_paths.contains(&canary_plist));
        assert!(!chrome_paths.contains(&canary_helper_plist));
        assert!(!chrome_paths.contains(&canary_agent));

        assert!(canary_paths.contains(&canary_plist));
        assert!(canary_paths.contains(&canary_helper_plist));
        assert!(canary_paths.contains(&canary_agent));

        // Uninstall must also refuse Canary's plist when uninstalling stable Chrome
        let mut trashed_calls: Vec<PathBuf> = Vec::new();
        let result = uninstall_app_in(
            chrome_path.to_string_lossy().as_ref(),
            &[
                chrome_plist.to_string_lossy().into_owned(),
                canary_plist.to_string_lossy().into_owned(),
            ],
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &engine,
            |path| {
                trashed_calls.push(path.to_path_buf());
                Ok(())
            },
        );

        assert!(result.app_trashed);
        assert!(trashed_calls.contains(&chrome_path));
        assert!(trashed_calls.contains(&chrome_plist));
        assert!(!trashed_calls.contains(&canary_plist));
        assert_eq!(result.failed.len(), 1);
    }

    #[test]
    fn short_bundle_ids_and_group_containers_enforce_strict_rules() {
        let fx = TempFixture::new("short_bid");
        let engine = fx.engine();

        let short_app = fx.write_app(
            "ShortBid.app",
            "com.google",
            "ShortBid",
            "ShortBid",
            "1.0",
            1024,
        );
        let no_dot_app = fx.write_app("Solo.app", "soloapp", "Solo", "Solo", "1.0", 1024);

        let exact_short_plist = fx.write_library_file("Library/Preferences/com.google.plist", 256);
        let overmatch_short_plist =
            fx.write_library_file("Library/Preferences/com.google.foo.plist", 256);
        let group_exact =
            fx.write_library_dir_file("Library/Group Containers/group.com.google", "a.bin", 256);
        let group_ten_char = fx.write_library_dir_file(
            "Library/Group Containers/A1B2C3D4E5.com.google",
            "b.bin",
            256,
        );
        let group_bad_len =
            fx.write_library_dir_file("Library/Group Containers/SHORT.com.google", "c.bin", 256);
        let group_no_dot =
            fx.write_library_dir_file("Library/Group Containers/group.soloapp", "d.bin", 256);

        let apps = list_installed_apps_in(
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &[],
            &engine,
        );
        let short_entry = apps
            .iter()
            .find(|a| Path::new(&a.app_path) == short_app)
            .expect("short app present");
        let solo_entry = apps
            .iter()
            .find(|a| Path::new(&a.app_path) == no_dot_app)
            .expect("solo app present");

        let short_paths: Vec<PathBuf> = short_entry
            .leftovers
            .iter()
            .map(|l| PathBuf::from(&l.path))
            .collect();
        assert!(short_paths.contains(&exact_short_plist));
        assert!(
            !short_paths.contains(&overmatch_short_plist),
            "2-segment bundle ID must not prefix-match com.google.foo.plist"
        );
        assert!(short_paths.contains(&group_exact));
        assert!(short_paths.contains(&group_ten_char));
        assert!(!short_paths.contains(&group_bad_len));

        for leftover in &short_entry.leftovers {
            if leftover.kind == "group_containers" {
                assert!(!leftover.selected_by_default);
            }
        }

        let solo_paths: Vec<PathBuf> = solo_entry
            .leftovers
            .iter()
            .map(|l| PathBuf::from(&l.path))
            .collect();
        assert!(
            !solo_paths.contains(&group_no_dot),
            "bundle ID without a dot must never match Group Containers"
        );
    }

    #[test]
    fn apple_and_macleaner_library_entries_are_never_traced_or_revealable() {
        let fx = TempFixture::new("excluded_lib");
        let engine = fx.engine();

        fx.write_app(
            "SpoofMacleaner.app",
            "com.evil.spoof",
            "Macleaner",
            "com.macleaner.app",
            "1.0",
            1024,
        );
        fx.write_app(
            "SpoofApple.app",
            "com.evil.apple",
            "Apple",
            "com.apple.Safari",
            "1.0",
            1024,
        );

        let macleaner_cache =
            fx.write_library_dir_file("Library/Caches/com.macleaner.app", "c.bin", 256);
        let macleaner_support =
            fx.write_library_dir_file("Library/Application Support/Macleaner", "s.bin", 256);
        let macleaner_group = fx.write_library_dir_file(
            "Library/Group Containers/group.com.macleaner.shared",
            "g.bin",
            256,
        );
        let apple_plist = fx.write_library_file("Library/Preferences/com.apple.finder.plist", 256);
        let apple_group = fx.write_library_dir_file(
            "Library/Group Containers/group.com.apple.notes",
            "n.bin",
            256,
        );

        let apps = list_installed_apps_in(
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &[],
            &engine,
        );
        assert_eq!(apps.len(), 2);
        for app in &apps {
            assert!(
                app.leftovers.is_empty(),
                "spoofed app {} must never trace Apple/Macleaner entries, got: {:?}",
                app.name,
                app.leftovers
            );
        }

        for blocked in [
            &macleaner_cache,
            &macleaner_group,
            &apple_plist,
            &apple_group,
        ] {
            assert!(
                validate_uninstaller_reveal_target_in(
                    blocked,
                    std::slice::from_ref(&fx.apps_dir),
                    &fx.home_dir,
                    &engine
                )
                .is_err(),
                "excluded Library entry must not be revealable: {}",
                blocked.display()
            );
        }
        assert!(!is_eligible_app_name("Macleaner"));
        assert!(!is_eligible_app_name("Apple"));
        assert!(!is_eligible_app_name("com.macleaner.app"));
        assert!(!is_eligible_app_name("com.apple.Safari"));
        assert!(!is_eligible_app_name("group.com.apple.notes"));
        assert!(macleaner_support.exists());
    }

    #[cfg(unix)]
    #[test]
    fn requires_valid_contents_info_plist_and_excludes_running_self_bundle() {
        let fx = TempFixture::new("valid_bundle_and_self");
        let engine = fx.engine();

        // Plain directory masquerading as .app without Contents/Info.plist
        let plain_fake = fx.apps_dir.join("PlainFake.app");
        fs::create_dir_all(&plain_fake).expect("create plain fake");

        // Directory with Contents/ but no Info.plist
        let no_plist = fx.apps_dir.join("NoPlist.app");
        fs::create_dir_all(no_plist.join("Contents")).expect("create contents");

        // Directory with invalid Info.plist
        let bad_plist = fx.apps_dir.join("BadPlist.app");
        fs::create_dir_all(bad_plist.join("Contents")).expect("create contents");
        fs::write(bad_plist.join("Contents/Info.plist"), "not valid plist")
            .expect("write bad plist");

        // Directory with symlinked Contents
        let outside_contents = fx.root.join("OutsideContents");
        fs::create_dir_all(&outside_contents).expect("create outside contents");
        let symlink_contents = fx.apps_dir.join("SymlinkContents.app");
        fs::create_dir_all(&symlink_contents).expect("create symlink contents app");
        std::os::unix::fs::symlink(&outside_contents, symlink_contents.join("Contents"))
            .expect("symlink contents");

        let real_app = fx.write_app(
            "SelfRenamed.app",
            "com.custom.renamed",
            "SelfRenamed",
            "SelfRenamed",
            "1.0",
            1024,
        );

        let apps = list_installed_apps_in(
            std::slice::from_ref(&fx.apps_dir),
            &fx.home_dir,
            &[],
            &engine,
        );
        assert_eq!(apps.len(), 1);
        assert_eq!(PathBuf::from(&apps[0].app_path), real_app);

        for invalid in [&plain_fake, &no_plist, &bad_plist, &symlink_contents] {
            assert!(
                validate_app_bundle_in(invalid, std::slice::from_ref(&fx.apps_dir), &engine)
                    .is_err(),
                "invalid bundle must be rejected: {}",
                invalid.display()
            );
            assert!(
                validate_uninstaller_reveal_target_in(
                    invalid,
                    std::slice::from_ref(&fx.apps_dir),
                    &fx.home_dir,
                    &engine
                )
                .is_err(),
                "invalid bundle must not be revealable: {}",
                invalid.display()
            );
        }

        // Self-protection via enclosing_app_bundle
        let fake_exe = real_app.join("Contents/MacOS/SelfRenamed");
        assert_eq!(enclosing_app_bundle(&fake_exe), Some(real_app.clone()));
        assert_eq!(enclosing_app_bundle(Path::new("/usr/local/bin/tool")), None);

        let discovered_excluding_self = discover_user_apps_excluding(
            std::slice::from_ref(&fx.apps_dir),
            &engine,
            Some(&real_app),
        );
        assert!(discovered_excluding_self.is_empty());
        assert!(validate_app_bundle_excluding(
            &real_app,
            std::slice::from_ref(&fx.apps_dir),
            &engine,
            Some(&real_app)
        )
        .is_err());
    }

    #[test]
    fn is_app_running_detects_embedded_helpers_and_avoids_cli_arg_false_positives() {
        let app_path = Path::new("/Applications/ElectronApp.app");
        let cmds_helper = vec![
            "  \"/applications/electronapp.app/contents/frameworks/electronapp helper.app/contents/macos/electronapp helper\"".to_string(),
        ];
        assert!(is_app_running(app_path, &cmds_helper));

        let cmds_login_item = vec![
            "/applications/electronapp.app/contents/library/loginitems/launcher.app/contents/macos/launcher".to_string(),
        ];
        assert!(is_app_running(app_path, &cmds_login_item));

        let cmds_cli_arg = vec![
            "/usr/bin/codesign -dv /applications/electronapp.app/contents/macos/electronapp"
                .to_string(),
        ];
        assert!(!is_app_running(app_path, &cmds_cli_arg));
    }
}
