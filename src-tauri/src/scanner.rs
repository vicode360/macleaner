//! Parallel filesystem scanner using jwalk and rayon for macOS directories.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use jwalk::{Parallelism, WalkDir, WalkDirGeneric};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::ai::{AppLanguage, ScanProfile};
pub(crate) use crate::disk_health::{read_disk_health, DiskHealth};
use crate::orphans::InstalledAppsIndex;
use crate::rules::{
    classify_subpath_localized, has_unsafe_raw_path_syntax, normalize_path,
    path_starts_with_platform, paths_equal_platform, RiskLevel, RuleEngine,
};
const BYTES_PER_MIB: u64 = 1024 * 1024;
const SECONDS_PER_DAY: u64 = 86_400;
const MAX_SUBITEMS: usize = 8;
const MAX_EXTENSIONS: usize = 5;

const SCAN_ROOT_SUFFIXES: &[&str] = &[
    "Library/Caches",
    "Library/Application Support",
    "Library/Developer",
    ".cache",
];

const FAST_SCAN_ROOT_SUFFIXES: &[&str] = &["Library/Caches", ".cache"];

const DIRECT_TARGET_SUFFIXES: &[&str] = &[
    ".cargo/registry",
    ".npm",
    ".ollama/models",
    ".gradle/caches",
    ".m2/repository",
    ".orbstack",
    "Library/pnpm/store",
    "Library/Logs",
    "Library/Containers/com.docker.docker",
];

const FAST_DIRECT_TARGET_SUFFIXES: &[&str] = &[
    "Library/Logs",
    ".npm",
    "Library/pnpm/store",
    ".cargo/registry",
    ".gradle/caches",
    ".m2/repository",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSubItem {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub days_since_modified: u64,
    pub is_dir: bool,
    pub risk: RiskLevel,
    pub reason: String,
    pub safe_to_clean: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionStat {
    pub ext: String,
    pub size_bytes: u64,
    pub file_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub category: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub days_since_modified: u64,
    pub risk: RiskLevel,
    pub reason: String,
    pub rule_id: Option<String>,
    pub ai_classified: bool,
    pub selected: bool,
    pub subitems: Vec<ScanSubItem>,
    pub cleanable_bytes: u64,
    pub top_extensions: Vec<ExtensionStat>,
    #[serde(default)]
    pub is_orphan_app: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    pub items: Vec<ScanItem>,
    pub total_bytes: u64,
    pub safe_bytes: u64,
    pub item_count: usize,
    pub skipped_permission_count: u64,
    pub duration_ms: u64,
    pub ai_available: bool,
    #[serde(default)]
    pub deduplicated_hardlinks: u64,
    #[serde(default)]
    pub hardlink_saved_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashFailure {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashResult {
    pub trashed_paths: Vec<String>,
    pub failed_paths: Vec<TrashFailure>,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "event",
    content = "data"
)]
pub enum ScanEvent {
    Started {
        total_targets: usize,
    },
    Progress {
        current_path: String,
        scanned_bytes: u64,
    },
    Finished {
        summary: ScanSummary,
    },
}

pub(crate) struct RawScanOutput {
    pub items: Vec<ScanItem>,
    pub skipped_permission_count: u64,
    pub started_at: Instant,
    pub deduplicated_hardlinks: u64,
    pub hardlink_saved_bytes: u64,
}

#[cfg(unix)]
struct FirstSeenHardlink {
    key: (u64, u64),
    bucket: PathBuf,
    file_path: PathBuf,
    size: u64,
}

#[derive(Default)]
struct LocalHardlinkTracker {
    #[cfg(unix)]
    seen: HashSet<(u64, u64)>,
    #[cfg(unix)]
    first_seen: Vec<FirstSeenHardlink>,
    dedup_count: u64,
    saved_bytes: u64,
}

impl LocalHardlinkTracker {
    #[cfg(unix)]
    fn record_or_skip(
        &mut self,
        meta: &fs::Metadata,
        bucket: &Path,
        file_path: &Path,
        size: u64,
    ) -> bool {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() <= 1 {
            return true;
        }
        let key = (meta.dev(), meta.ino());
        if !self.seen.insert(key) {
            self.dedup_count = self.dedup_count.saturating_add(1);
            self.saved_bytes = self.saved_bytes.saturating_add(size);
            return false;
        }
        self.first_seen.push(FirstSeenHardlink {
            key,
            bucket: bucket.to_path_buf(),
            file_path: file_path.to_path_buf(),
            size,
        });
        true
    }

    #[cfg(not(unix))]
    fn record_or_skip(
        &mut self,
        _meta: &fs::Metadata,
        _bucket: &Path,
        _file_path: &Path,
        _size: u64,
    ) -> bool {
        true
    }
}
#[derive(Default)]
struct ChildStats {
    size_bytes: u64,
    file_count: u64,
    latest_modified: Option<SystemTime>,
    is_dir: bool,
}

impl ChildStats {
    fn record(&mut self, size_bytes: u64, modified: Option<SystemTime>, is_dir: bool) {
        self.size_bytes = self.size_bytes.saturating_add(size_bytes);
        self.file_count = self.file_count.saturating_add(1);
        self.is_dir |= is_dir;
        if let Some(mtime) = modified {
            self.latest_modified = Some(match self.latest_modified {
                Some(current) => current.max(mtime),
                None => mtime,
            });
        }
    }

    fn merge(&mut self, other: Self) {
        self.size_bytes = self.size_bytes.saturating_add(other.size_bytes);
        self.file_count = self.file_count.saturating_add(other.file_count);
        self.is_dir |= other.is_dir;
        if let Some(mtime) = other.latest_modified {
            self.latest_modified = Some(match self.latest_modified {
                Some(current) => current.max(mtime),
                None => mtime,
            });
        }
    }
}

#[derive(Default)]
struct DirStats {
    size_bytes: u64,
    file_count: u64,
    latest_modified: Option<SystemTime>,
    depth1: HashMap<OsString, ChildStats>,
    depth2: HashMap<OsString, HashMap<OsString, ChildStats>>,
    extensions: HashMap<String, (u64, u64)>,
}

impl DirStats {
    fn record_extension(&mut self, file_path: &Path, size_bytes: u64) {
        let Some(ext) = file_path.extension().and_then(|e| e.to_str()) else {
            return;
        };
        if ext.is_empty() || ext.len() > 16 {
            return;
        }
        if ext.is_ascii() {
            let mut buf = [0_u8; 17];
            buf[0] = b'.';
            for (dst, src) in buf[1..=ext.len()].iter_mut().zip(ext.bytes()) {
                *dst = src.to_ascii_lowercase();
            }
            if let Ok(key) = std::str::from_utf8(&buf[..=ext.len()]) {
                if let Some(entry) = self.extensions.get_mut(key) {
                    entry.0 = entry.0.saturating_add(size_bytes);
                    entry.1 = entry.1.saturating_add(1);
                } else {
                    self.extensions.insert(key.to_owned(), (size_bytes, 1));
                }
                return;
            }
        }
        let key = format!(".{}", ext.to_lowercase());
        let entry = self.extensions.entry(key).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(size_bytes);
        entry.1 = entry.1.saturating_add(1);
    }

    #[cfg(unix)]
    fn subtract_extension(&mut self, file_path: &Path, size_bytes: u64) {
        let Some(ext) = file_path.extension().and_then(|e| e.to_str()) else {
            return;
        };
        if ext.is_empty() || ext.len() > 16 {
            return;
        }
        let key = format!(".{}", ext.to_lowercase());
        let remove = if let Some(entry) = self.extensions.get_mut(&key) {
            entry.0 = entry.0.saturating_sub(size_bytes);
            entry.1 = entry.1.saturating_sub(1);
            entry.0 == 0 && entry.1 == 0
        } else {
            false
        };
        if remove {
            self.extensions.remove(&key);
        }
    }

    #[cfg(unix)]
    fn subtract_file(&mut self, bucket: &Path, file_path: &Path, size_bytes: u64) {
        self.size_bytes = self.size_bytes.saturating_sub(size_bytes);
        self.file_count = self.file_count.saturating_sub(1);
        self.subtract_extension(file_path, size_bytes);

        let Ok(rel) = file_path.strip_prefix(bucket) else {
            return;
        };
        let mut comps = rel.components().filter_map(|c| match c {
            Component::Normal(part) => Some(part),
            _ => None,
        });
        let Some(first) = comps.next() else {
            return;
        };
        let second = comps.next();

        if let Some(d1) = self.depth1.get_mut(first) {
            d1.size_bytes = d1.size_bytes.saturating_sub(size_bytes);
            d1.file_count = d1.file_count.saturating_sub(1);
        }
        if let Some(second_part) = second {
            if let Some(d2) = self
                .depth2
                .get_mut(first)
                .and_then(|map| map.get_mut(second_part))
            {
                d2.size_bytes = d2.size_bytes.saturating_sub(size_bytes);
                d2.file_count = d2.file_count.saturating_sub(1);
            }
        }
    }

    fn record_file(
        &mut self,
        bucket: &Path,
        file_path: &Path,
        size_bytes: u64,
        modified: Option<SystemTime>,
    ) {
        self.size_bytes = self.size_bytes.saturating_add(size_bytes);
        self.file_count = self.file_count.saturating_add(1);
        if let Some(mtime) = modified {
            self.latest_modified = Some(match self.latest_modified {
                Some(current) => current.max(mtime),
                None => mtime,
            });
        }

        self.record_extension(file_path, size_bytes);

        let Ok(rel) = file_path.strip_prefix(bucket) else {
            return;
        };
        let mut comps = rel.components().filter_map(|c| match c {
            Component::Normal(part) => Some(part),
            _ => None,
        });

        let Some(first) = comps.next() else {
            return;
        };
        let second = comps.next();
        let third = comps.next();

        if let Some(d1) = self.depth1.get_mut(first) {
            d1.record(size_bytes, modified, second.is_some());
        } else {
            let mut stats = ChildStats::default();
            stats.record(size_bytes, modified, second.is_some());
            self.depth1.insert(first.to_os_string(), stats);
        }

        if let Some(second_part) = second {
            let d2_map = if let Some(map) = self.depth2.get_mut(first) {
                map
            } else {
                self.depth2.entry(first.to_os_string()).or_default()
            };
            if let Some(d2) = d2_map.get_mut(second_part) {
                d2.record(size_bytes, modified, third.is_some());
            } else {
                let mut stats = ChildStats::default();
                stats.record(size_bytes, modified, third.is_some());
                d2_map.insert(second_part.to_os_string(), stats);
            }
        }
    }

    fn merge(&mut self, other: Self) {
        self.size_bytes = self.size_bytes.saturating_add(other.size_bytes);
        self.file_count = self.file_count.saturating_add(other.file_count);
        if let Some(mtime) = other.latest_modified {
            self.latest_modified = Some(match self.latest_modified {
                Some(current) => current.max(mtime),
                None => mtime,
            });
        }

        for (d1_name, stats) in other.depth1 {
            self.depth1.entry(d1_name).or_default().merge(stats);
        }
        for (d1_name, d2_map) in other.depth2 {
            let target = self.depth2.entry(d1_name).or_default();
            for (d2_name, stats) in d2_map {
                target.entry(d2_name).or_default().merge(stats);
            }
        }
        for (ext, (bytes, count)) in other.extensions {
            let entry = self.extensions.entry(ext).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(bytes);
            entry.1 = entry.1.saturating_add(count);
        }
    }
}

pub(crate) fn scan_roots_for_profile(home_dir: &Path, profile: ScanProfile) -> Vec<PathBuf> {
    let suffixes = match profile {
        ScanProfile::Fast => FAST_SCAN_ROOT_SUFFIXES,
        ScanProfile::Full => SCAN_ROOT_SUFFIXES,
    };
    suffixes
        .iter()
        .map(|suffix| normalize_path(&home_dir.join(suffix)))
        .collect()
}

pub(crate) fn direct_targets_for_profile(home_dir: &Path, profile: ScanProfile) -> Vec<PathBuf> {
    let suffixes = match profile {
        ScanProfile::Fast => FAST_DIRECT_TARGET_SUFFIXES,
        ScanProfile::Full => DIRECT_TARGET_SUFFIXES,
    };
    suffixes
        .iter()
        .map(|suffix| normalize_path(&home_dir.join(suffix)))
        .collect()
}

#[cfg(test)]
pub(crate) fn default_scan_roots(home_dir: &Path) -> Vec<PathBuf> {
    scan_roots_for_profile(home_dir, ScanProfile::Full)
}

#[cfg(test)]
pub(crate) fn default_direct_targets(home_dir: &Path) -> Vec<PathBuf> {
    direct_targets_for_profile(home_dir, ScanProfile::Full)
}

fn is_ignored_path(candidate: &Path, ignored_paths: &[PathBuf]) -> bool {
    ignored_paths
        .iter()
        .any(|ignored| path_starts_with_platform(candidate, ignored))
}

fn deduplicate_nested_paths(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort_by_key(|path| path.components().count());
    let mut deduped: Vec<PathBuf> = Vec::with_capacity(paths.len());
    for path in paths {
        if !deduped
            .iter()
            .any(|existing| path_starts_with_platform(&path, existing))
        {
            deduped.push(path);
        }
    }
    deduped
}

#[cfg(test)]
pub(crate) fn scan_with_engine(
    engine: &RuleEngine,
    min_mb: u64,
    on_event: &(impl Fn(ScanEvent) + Sync),
) -> RawScanOutput {
    scan_with_engine_and_ignored(engine, &[], min_mb, on_event)
}

#[cfg(test)]
pub(crate) fn scan_with_engine_and_ignored(
    engine: &RuleEngine,
    ignored_paths: &[PathBuf],
    min_mb: u64,
    on_event: &(impl Fn(ScanEvent) + Sync),
) -> RawScanOutput {
    scan_with_engine_localized(engine, ignored_paths, min_mb, AppLanguage::En, on_event)
}

#[cfg(test)]
pub(crate) fn scan_with_engine_localized(
    engine: &RuleEngine,
    ignored_paths: &[PathBuf],
    min_mb: u64,
    language: AppLanguage,
    on_event: &(impl Fn(ScanEvent) + Sync),
) -> RawScanOutput {
    scan_with_engine_profile(
        engine,
        ignored_paths,
        min_mb,
        language,
        ScanProfile::Full,
        on_event,
    )
}

pub(crate) fn scan_with_engine_profile(
    engine: &RuleEngine,
    ignored_paths: &[PathBuf],
    min_mb: u64,
    language: AppLanguage,
    profile: ScanProfile,
    on_event: &(impl Fn(ScanEvent) + Sync),
) -> RawScanOutput {
    let roots = scan_roots_for_profile(engine.home_dir(), profile);
    let direct_targets = direct_targets_for_profile(engine.home_dir(), profile);
    let orphans = match profile {
        ScanProfile::Fast => InstalledAppsIndex::default(),
        ScanProfile::Full => InstalledAppsIndex::build_default(),
    };
    scan_roots_and_direct_localized(
        engine,
        &roots,
        &direct_targets,
        ignored_paths,
        min_mb,
        language,
        &orphans,
        on_event,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal scanner entrypoint threading scan configuration and orphan index"
)]
pub(crate) fn scan_roots_and_direct_localized(
    engine: &RuleEngine,
    roots: &[PathBuf],
    direct_targets: &[PathBuf],
    ignored_paths: &[PathBuf],
    min_mb: u64,
    language: AppLanguage,
    orphans: &InstalledAppsIndex,
    on_event: &(impl Fn(ScanEvent) + Sync),
) -> RawScanOutput {
    let started_at = Instant::now();
    let min_bytes = min_mb.saturating_mul(BYTES_PER_MIB);
    let normalized_ignored = Arc::new(
        ignored_paths
            .iter()
            .map(|path| normalize_path(path))
            .collect::<Vec<_>>(),
    );

    let active_roots = deduplicate_nested_paths(
        roots
            .iter()
            .map(|root| normalize_path(root))
            .filter(|root| {
                fs::symlink_metadata(root).is_ok_and(|meta| meta.file_type().is_dir())
                    && !engine.is_protected_path(root)
                    && !is_ignored_path(root, &normalized_ignored)
            })
            .collect(),
    );

    let active_direct = deduplicate_nested_paths(
        direct_targets
            .iter()
            .map(|target| normalize_path(target))
            .filter(|target| {
                fs::symlink_metadata(target).is_ok_and(|meta| meta.file_type().is_dir())
                    && !engine.is_protected_path(target)
                    && !is_ignored_path(target, &normalized_ignored)
                    && !active_roots
                        .iter()
                        .any(|root| path_starts_with_platform(target, root))
            })
            .collect(),
    );

    on_event(ScanEvent::Started {
        total_targets: active_roots.len() + active_direct.len(),
    });

    let skipped_counter = Arc::new(AtomicU64::new(0));
    let scanned_bytes_counter = Arc::new(AtomicU64::new(0));

    let (root_results, direct_results) = rayon::join(
        || -> Vec<(HashMap<PathBuf, DirStats>, LocalHardlinkTracker)> {
            active_roots
                .par_iter()
                .map(|root| {
                    scan_single_root(
                        engine,
                        root,
                        Arc::clone(&normalized_ignored),
                        Arc::clone(&skipped_counter),
                        Arc::clone(&scanned_bytes_counter),
                        on_event,
                    )
                })
                .collect()
        },
        || -> Vec<(PathBuf, DirStats, LocalHardlinkTracker)> {
            active_direct
                .par_iter()
                .map(|target| {
                    let (stats, tracker) = scan_direct_target(
                        engine,
                        target,
                        Arc::clone(&normalized_ignored),
                        Arc::clone(&skipped_counter),
                        Arc::clone(&scanned_bytes_counter),
                        on_event,
                    );
                    (target.clone(), stats, tracker)
                })
                .collect()
        },
    );

    let mut aggregated: HashMap<PathBuf, DirStats> = HashMap::new();
    #[cfg(unix)]
    let mut global_seen_hardlinks: HashSet<(u64, u64)> = HashSet::new();
    let mut deduplicated_hardlinks = 0_u64;
    let mut hardlink_saved_bytes = 0_u64;

    let mut merge_hardlinks =
        |tracker: LocalHardlinkTracker, aggregated: &mut HashMap<PathBuf, DirStats>| {
            deduplicated_hardlinks = deduplicated_hardlinks.saturating_add(tracker.dedup_count);
            hardlink_saved_bytes = hardlink_saved_bytes.saturating_add(tracker.saved_bytes);
            #[cfg(unix)]
            for seen in tracker.first_seen {
                if !global_seen_hardlinks.insert(seen.key) {
                    deduplicated_hardlinks = deduplicated_hardlinks.saturating_add(1);
                    hardlink_saved_bytes = hardlink_saved_bytes.saturating_add(seen.size);
                    if let Some(stats) = aggregated.get_mut(&seen.bucket) {
                        stats.subtract_file(&seen.bucket, &seen.file_path, seen.size);
                    }
                }
            }
        };

    for (map, tracker) in root_results {
        for (dir_path, stats) in map {
            aggregated.entry(dir_path).or_default().merge(stats);
        }
        merge_hardlinks(tracker, &mut aggregated);
    }
    for (dir_path, stats, tracker) in direct_results {
        if stats.size_bytes > 0 {
            aggregated.entry(dir_path).or_default().merge(stats);
        }
        merge_hardlinks(tracker, &mut aggregated);
    }

    let now = SystemTime::now();
    let mut items: Vec<ScanItem> = aggregated
        .into_par_iter()
        .filter(|(_, stats)| stats.size_bytes > 0 && stats.size_bytes >= min_bytes)
        .map(|(dir_path, stats)| build_scan_item(engine, orphans, &dir_path, &stats, now, language))
        .collect();

    let item_paths: Vec<PathBuf> = items.iter().map(|i| PathBuf::from(&i.path)).collect();
    for (idx, item) in items.iter_mut().enumerate() {
        let candidate = &item_paths[idx];
        let has_split_child = item_paths.iter().enumerate().any(|(other_idx, other)| {
            other_idx != idx
                && path_starts_with_platform(other, candidate)
                && !paths_equal_platform(other, candidate)
        });
        if has_split_child {
            item.risk = RiskLevel::Alto;
            item.selected = false;
            item.cleanable_bytes = 0;
        }
    }

    items.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.name.cmp(&b.name))
    });

    RawScanOutput {
        items,
        skipped_permission_count: skipped_counter.load(Ordering::Relaxed),
        started_at,
        deduplicated_hardlinks,
        hardlink_saved_bytes,
    }
}

pub(crate) fn summarize_scan(
    items: Vec<ScanItem>,
    skipped_permission_count: u64,
    started_at: Instant,
    ai_available: bool,
) -> ScanSummary {
    let total_bytes = items.iter().map(|item| item.size_bytes).sum();
    let safe_bytes = items.iter().map(|item| item.cleanable_bytes).sum();
    let item_count = items.len();

    ScanSummary {
        items,
        total_bytes,
        safe_bytes,
        item_count,
        skipped_permission_count,
        duration_ms: u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX),
        ai_available,
        deduplicated_hardlinks: 0,
        hardlink_saved_bytes: 0,
    }
}

pub(crate) fn summarize_raw(raw: RawScanOutput, ai_available: bool) -> ScanSummary {
    let mut summary = summarize_scan(
        raw.items,
        raw.skipped_permission_count,
        raw.started_at,
        ai_available,
    );
    summary.deduplicated_hardlinks = raw.deduplicated_hardlinks;
    summary.hardlink_saved_bytes = raw.hardlink_saved_bytes;
    summary
}

fn is_within_cleanable_scope(engine: &RuleEngine, canonical_target: &Path) -> bool {
    let Ok(canonical_home) = fs::canonicalize(engine.home_dir()) else {
        return false;
    };

    if !path_starts_with_platform(canonical_target, &canonical_home)
        || paths_equal_platform(canonical_target, &canonical_home)
    {
        return false;
    }

    for suffix in SCAN_ROOT_SUFFIXES {
        let allowed_root = normalize_path(&canonical_home.join(suffix));
        if path_starts_with_platform(canonical_target, &allowed_root)
            && !paths_equal_platform(canonical_target, &allowed_root)
        {
            return true;
        }
    }

    for suffix in DIRECT_TARGET_SUFFIXES {
        let allowed_target = normalize_path(&canonical_home.join(suffix));
        if path_starts_with_platform(canonical_target, &allowed_target) {
            return true;
        }
    }

    false
}

pub(crate) fn validate_cleanable_target(
    engine: &RuleEngine,
    raw_path: &str,
) -> Result<PathBuf, &'static str> {
    let candidate = Path::new(raw_path);
    if !candidate.is_absolute() || has_unsafe_raw_path_syntax(candidate) {
        return Err("Path is protected by system safety policy.");
    }

    let normalized = normalize_path(candidate);
    if engine.is_protected_or_ancestor(&normalized) {
        return Err("Path is protected by system safety policy.");
    }

    let meta = fs::symlink_metadata(&normalized).map_err(|_| "Item not found on disk.")?;
    if meta.file_type().is_symlink() {
        return Err("Path is protected by system safety policy.");
    }

    let canonical = fs::canonicalize(&normalized).map_err(|_| "Item not found on disk.")?;
    if engine.is_protected_or_ancestor(&canonical) || !is_within_cleanable_scope(engine, &canonical)
    {
        return Err("Path is protected by system safety policy.");
    }

    Ok(canonical)
}

pub(crate) fn move_items_to_trash(
    engine: &RuleEngine,
    paths: &[String],
    known_sizes: &HashMap<String, u64>,
) -> TrashResult {
    let mut trashed_paths = Vec::new();
    let mut failed_paths = Vec::new();
    let mut freed_bytes = 0_u64;

    let mut normalized_inputs: Vec<(String, PathBuf)> = paths
        .iter()
        .map(|raw| (raw.clone(), normalize_path(Path::new(raw))))
        .collect();
    normalized_inputs.sort_by_key(|(_, p)| p.components().count());

    let mut accepted_normalized: Vec<PathBuf> = Vec::new();
    let mut accepted_canonical: Vec<PathBuf> = Vec::new();

    for (raw_path, normalized) in normalized_inputs {
        let raw_candidate = Path::new(&raw_path);
        if raw_candidate.is_absolute()
            && !has_unsafe_raw_path_syntax(raw_candidate)
            && accepted_normalized
                .iter()
                .any(|parent| path_starts_with_platform(&normalized, parent))
        {
            continue;
        }

        let canonical_path = match validate_cleanable_target(engine, &raw_path) {
            Ok(path) => path,
            Err(reason) => {
                failed_paths.push(TrashFailure {
                    path: raw_path,
                    reason: reason.to_string(),
                });
                continue;
            }
        };

        if accepted_canonical
            .iter()
            .any(|parent| path_starts_with_platform(&canonical_path, parent))
        {
            continue;
        }

        match trash::delete(&canonical_path) {
            Ok(()) => {
                freed_bytes =
                    freed_bytes.saturating_add(known_sizes.get(&raw_path).copied().unwrap_or(0));
                accepted_normalized.push(normalized);
                accepted_canonical.push(canonical_path);
                trashed_paths.push(raw_path);
            }
            Err(err) => {
                failed_paths.push(TrashFailure {
                    path: raw_path,
                    reason: err.to_string(),
                });
            }
        }
    }

    TrashResult {
        trashed_paths,
        failed_paths,
        freed_bytes,
    }
}

#[must_use]
pub(crate) fn sanitize_relative_path(path: &Path, home_dir: &Path) -> String {
    if let Ok(stripped) = path.strip_prefix(home_dir) {
        return format!("~/{}", stripped.to_string_lossy());
    }
    path.to_string_lossy().into_owned()
}

#[cfg(target_os = "macos")]
#[must_use]
pub(crate) fn effective_file_size(meta: &std::fs::Metadata) -> u64 {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    const UF_COMPRESSED: u32 = 0x0000_0020;
    const SMALL_INLINE_THRESHOLD: u64 = 64 * 1024;

    if (meta.st_flags() & SF_DATALESS) != 0 {
        return 0;
    }
    let apparent = meta.st_size();
    let allocated = meta.st_blocks().saturating_mul(512);
    if allocated > 0 {
        apparent.min(allocated)
    } else if (meta.st_flags() & UF_COMPRESSED) != 0 || apparent <= SMALL_INLINE_THRESHOLD {
        apparent
    } else {
        0
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
#[must_use]
pub(crate) fn effective_file_size(meta: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    const SMALL_INLINE_THRESHOLD: u64 = 64 * 1024;
    let apparent = meta.len();
    let allocated = meta.blocks().saturating_mul(512);
    if allocated > 0 {
        apparent.min(allocated)
    } else if apparent <= SMALL_INLINE_THRESHOLD {
        apparent
    } else {
        0
    }
}

#[cfg(not(unix))]
#[must_use]
pub(crate) fn effective_file_size(meta: &std::fs::Metadata) -> u64 {
    meta.len()
}

#[must_use]
pub(crate) fn dir_disk_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.file_type().is_file() {
        return effective_file_size(&meta);
    }
    if !meta.file_type().is_dir() {
        return 0;
    }

    let mut total = 0_u64;
    for entry_result in WalkDir::new(path)
        .parallelism(Parallelism::Serial)
        .skip_hidden(false)
        .follow_links(false)
    {
        let Ok(entry) = entry_result else {
            continue;
        };
        if entry.file_type().is_symlink() || !entry.file_type().is_file() {
            continue;
        }
        match entry.metadata() {
            Ok(entry_meta) => {
                total = total.saturating_add(effective_file_size(&entry_meta));
            }
            Err(err)
                if err
                    .io_error()
                    .is_some_and(|io_err| is_ignorable_io_error(io_err.kind())) => {}
            Err(_) => {}
        }
    }
    total
}

fn count_if_ignorable_jwalk_err(err: &jwalk::Error, skipped_counter: &AtomicU64) {
    if err
        .io_error()
        .is_some_and(|io_err| is_ignorable_io_error(io_err.kind()))
    {
        skipped_counter.fetch_add(1, Ordering::Relaxed);
    }
}

fn should_retain_walk_child<C: jwalk::ClientState>(
    child_result: &jwalk::Result<jwalk::DirEntry<C>>,
    engine: &RuleEngine,
    ignored_paths: &[PathBuf],
    skipped_counter: &AtomicU64,
) -> bool {
    let entry = match child_result {
        Ok(entry) => entry,
        Err(err) => {
            count_if_ignorable_jwalk_err(err, skipped_counter);
            return false;
        }
    };
    if entry.file_type().is_symlink() {
        return false;
    }
    let entry_path = entry.path();
    !engine.is_protected_normalized(&entry_path) && !is_ignored_path(&entry_path, ignored_paths)
}

fn extract_file_metadata<C: jwalk::ClientState>(
    entry_result: jwalk::Result<jwalk::DirEntry<C>>,
    skipped_counter: &AtomicU64,
) -> Option<(jwalk::DirEntry<C>, fs::Metadata)> {
    let entry = match entry_result {
        Ok(entry) => entry,
        Err(err) => {
            count_if_ignorable_jwalk_err(&err, skipped_counter);
            return None;
        }
    };

    if let Some(ref read_err) = entry.read_children_error {
        count_if_ignorable_jwalk_err(read_err, skipped_counter);
    }

    if !entry.file_type().is_file() {
        return None;
    }

    match entry.metadata() {
        Ok(meta) => Some((entry, meta)),
        Err(err) => {
            count_if_ignorable_jwalk_err(&err, skipped_counter);
            None
        }
    }
}

fn emit_scan_progress(
    path: &Path,
    home_dir: &Path,
    added_bytes: u64,
    scanned_bytes_counter: &AtomicU64,
    on_event: &(impl Fn(ScanEvent) + Sync),
) {
    let total_scanned =
        scanned_bytes_counter.fetch_add(added_bytes, Ordering::Relaxed) + added_bytes;
    on_event(ScanEvent::Progress {
        current_path: sanitize_relative_path(path, home_dir),
        scanned_bytes: total_scanned,
    });
}

fn scan_single_root(
    engine: &RuleEngine,
    root: &Path,
    ignored_paths: Arc<Vec<PathBuf>>,
    skipped_counter: Arc<AtomicU64>,
    scanned_bytes_counter: Arc<AtomicU64>,
    on_event: &(impl Fn(ScanEvent) + Sync),
) -> (HashMap<PathBuf, DirStats>, LocalHardlinkTracker) {
    let engine_ref = engine.clone();
    let skipped_in_walk = Arc::clone(&skipped_counter);
    let root_path = root.to_path_buf();

    let walker = WalkDirGeneric::<(Option<Arc<PathBuf>>, Option<Arc<PathBuf>>)>::new(root)
        .parallelism(Parallelism::Serial)
        .follow_links(false)
        .skip_hidden(false)
        .process_read_dir(move |_depth, dir_path, read_dir_state, children| {
            if dir_path == root_path.as_path() {
                *read_dir_state = None;
            } else if read_dir_state.is_none() || engine_ref.classify_path(dir_path).is_some() {
                *read_dir_state = Some(Arc::new(dir_path.to_path_buf()));
            }

            let current_bucket = read_dir_state.as_ref();

            children.retain_mut(|child_result| {
                if !should_retain_walk_child(
                    child_result,
                    &engine_ref,
                    &ignored_paths,
                    &skipped_in_walk,
                ) {
                    return false;
                }
                if let Ok(entry) = child_result {
                    if entry.file_type().is_file() {
                        let Some(bucket) = current_bucket else {
                            return false;
                        };
                        entry.client_state = Some(Arc::clone(bucket));
                    }
                }
                true
            });
        });

    let mut buckets: HashMap<PathBuf, DirStats> = HashMap::new();
    let mut hardlinks = LocalHardlinkTracker::default();
    let mut total_root_bytes = 0_u64;

    for entry_result in walker {
        let Some((entry, meta)) = extract_file_metadata(entry_result, &skipped_counter) else {
            continue;
        };

        let Some(bucket) = entry.client_state.as_ref() else {
            continue;
        };

        let size = effective_file_size(&meta);
        let file_path = entry.path();
        if !hardlinks.record_or_skip(&meta, bucket.as_path(), &file_path, size) {
            continue;
        }
        let mtime = meta.modified().ok();
        total_root_bytes = total_root_bytes.saturating_add(size);

        if let Some(stats) = buckets.get_mut(bucket.as_path()) {
            stats.record_file(bucket.as_path(), &file_path, size, mtime);
        } else {
            let mut stats = DirStats::default();
            stats.record_file(bucket.as_path(), &file_path, size, mtime);
            buckets.insert((**bucket).clone(), stats);
        }
    }

    emit_scan_progress(
        root,
        engine.home_dir(),
        total_root_bytes,
        &scanned_bytes_counter,
        on_event,
    );

    (buckets, hardlinks)
}

fn scan_direct_target(
    engine: &RuleEngine,
    target: &Path,
    ignored_paths: Arc<Vec<PathBuf>>,
    skipped_counter: Arc<AtomicU64>,
    scanned_bytes_counter: Arc<AtomicU64>,
    on_event: &(impl Fn(ScanEvent) + Sync),
) -> (DirStats, LocalHardlinkTracker) {
    let engine_ref = engine.clone();
    let skipped_in_walk = Arc::clone(&skipped_counter);

    let walker = WalkDir::new(target)
        .parallelism(Parallelism::Serial)
        .follow_links(false)
        .skip_hidden(false)
        .process_read_dir(move |_depth, _dir_path, _state, children| {
            children.retain(|child_result| {
                should_retain_walk_child(
                    child_result,
                    &engine_ref,
                    &ignored_paths,
                    &skipped_in_walk,
                )
            });
        });

    let mut stats = DirStats::default();
    let mut hardlinks = LocalHardlinkTracker::default();
    for entry_result in walker {
        let Some((entry, meta)) = extract_file_metadata(entry_result, &skipped_counter) else {
            continue;
        };

        let size = effective_file_size(&meta);
        let file_path = entry.path();
        if !hardlinks.record_or_skip(&meta, target, &file_path, size) {
            continue;
        }
        stats.record_file(target, &file_path, size, meta.modified().ok());
    }

    emit_scan_progress(
        target,
        engine.home_dir(),
        stats.size_bytes,
        &scanned_bytes_counter,
        on_event,
    );

    (stats, hardlinks)
}

pub(crate) fn orphan_reason(language: AppLanguage) -> &'static str {
    match language {
        AppLanguage::En => "Leftover data from an uninstalled app.",
        AppLanguage::PtBr => "Dados residuais de um app desinstalado.",
        AppLanguage::Es => "Datos residuales de una app desinstalada.",
    }
}

pub(crate) fn unknown_subitem_reason(language: AppLanguage) -> &'static str {
    match language {
        AppLanguage::En => "Subfolder without a known rule — review before removing.",
        AppLanguage::PtBr => "Subpasta sem regra conhecida — revise antes de remover.",
        AppLanguage::Es => "Subcarpeta sin regla conocida — revisa antes de eliminar.",
    }
}

fn build_scan_item(
    engine: &RuleEngine,
    orphans: &InstalledAppsIndex,
    dir_path: &Path,
    stats: &DirStats,
    now: SystemTime,
    language: AppLanguage,
) -> ScanItem {
    let path_str = dir_path.to_string_lossy().into_owned();
    let fallback_name = dir_path.file_name().map_or_else(
        || path_str.clone(),
        |name| name.to_string_lossy().into_owned(),
    );
    let days_since_modified = days_since(stats.latest_modified, now);

    let matched_rule = engine.classify_path(dir_path);
    let is_orphan = matched_rule.is_none() && orphans.is_likely_orphan(dir_path, engine.home_dir());
    let orphan_in_caches = is_orphan && {
        let caches_dir = normalize_path(&engine.home_dir().join("Library/Caches"));
        dir_path
            .parent()
            .is_some_and(|parent| paths_equal_platform(&normalize_path(parent), &caches_dir))
    };

    let parent_hint = matched_rule
        .map(|r| (r.risk, r.localized_reason(language)))
        .or_else(|| orphan_in_caches.then(|| (RiskLevel::Baixo, orphan_reason(language))));

    let subitems = build_subitems(dir_path, stats, now, parent_hint, language);
    let top_extensions = build_top_extensions(stats);

    if let Some(rule) = matched_rule {
        let has_high_sub = subitems.iter().any(|s| matches!(s.risk, RiskLevel::Alto));
        let risk = if has_high_sub && matches!(rule.risk, RiskLevel::Baixo) {
            RiskLevel::Medio
        } else {
            rule.risk
        };
        let selected = rule.selected_by_default && !has_high_sub;
        let cleanable_bytes = compute_cleanable_bytes(risk, stats.size_bytes, &subitems);
        return ScanItem {
            id: format!("{}:{}", rule.id, path_str),
            name: rule.name.clone(),
            path: path_str,
            category: rule.category.clone(),
            size_bytes: stats.size_bytes,
            file_count: stats.file_count,
            days_since_modified,
            risk,
            reason: rule.localized_reason(language).to_string(),
            rule_id: Some(rule.id.clone()),
            ai_classified: false,
            selected,
            subitems,
            cleanable_bytes,
            top_extensions,
            is_orphan_app: false,
        };
    }

    if is_orphan {
        let has_high_sub = subitems.iter().any(|s| matches!(s.risk, RiskLevel::Alto));
        let risk = if orphan_in_caches && !has_high_sub {
            RiskLevel::Baixo
        } else {
            RiskLevel::Medio
        };
        let selected = false;
        let cleanable_bytes = compute_cleanable_bytes(risk, stats.size_bytes, &subitems);
        return ScanItem {
            id: format!("orphan:{path_str}"),
            name: fallback_name,
            path: path_str,
            category: "orphan".to_string(),
            size_bytes: stats.size_bytes,
            file_count: stats.file_count,
            days_since_modified,
            risk,
            reason: orphan_reason(language).to_string(),
            rule_id: None,
            ai_classified: false,
            selected,
            subitems,
            cleanable_bytes,
            top_extensions,
            is_orphan_app: true,
        };
    }

    let cleanable_bytes = compute_cleanable_bytes(RiskLevel::Alto, stats.size_bytes, &subitems);
    ScanItem {
        id: format!("unclassified:{path_str}"),
        name: fallback_name,
        path: path_str,
        category: infer_category(dir_path),
        size_bytes: stats.size_bytes,
        file_count: stats.file_count,
        days_since_modified,
        risk: RiskLevel::Alto,
        reason: summarize_unknown_subitems(&subitems, language),
        rule_id: None,
        ai_classified: false,
        selected: false,
        subitems,
        cleanable_bytes,
        top_extensions,
        is_orphan_app: false,
    }
}

fn build_subitems(
    bucket: &Path,
    stats: &DirStats,
    now: SystemTime,
    parent_rule: Option<(RiskLevel, &str)>,
    language: AppLanguage,
) -> Vec<ScanSubItem> {
    let mut candidates: Vec<(PathBuf, &ChildStats)> = Vec::new();

    for (d1_name, d1_stats) in &stats.depth1 {
        if d1_stats.size_bytes == 0 {
            continue;
        }
        let d1_path = bucket.join(d1_name);
        let expanded = d1_stats.is_dir
            && d1_stats.size_bytes.saturating_mul(2) >= stats.size_bytes
            && stats
                .depth2
                .get(d1_name)
                .is_some_and(|map| map.values().filter(|s| s.size_bytes > 0).count() >= 2);

        if expanded {
            if let Some(d2_map) = stats.depth2.get(d1_name) {
                for (d2_name, d2_stats) in d2_map {
                    if d2_stats.size_bytes > 0 {
                        candidates.push((d1_path.join(d2_name), d2_stats));
                    }
                }
                continue;
            }
        }

        candidates.push((d1_path, d1_stats));
    }

    candidates.sort_by(|(p_a, s_a), (p_b, s_b)| {
        s_b.size_bytes
            .cmp(&s_a.size_bytes)
            .then_with(|| p_a.cmp(p_b))
    });

    let has_mib_children = candidates
        .iter()
        .any(|(_, s)| s.size_bytes >= BYTES_PER_MIB);
    let filtered = candidates
        .into_iter()
        .filter(|(_, s)| !has_mib_children || s.size_bytes >= BYTES_PER_MIB)
        .take(MAX_SUBITEMS);

    filtered
        .map(|(sub_path, sub_stats)| {
            let rel_name = sub_path.strip_prefix(bucket).map_or_else(
                |_| sub_path.to_string_lossy().into_owned(),
                |rel| rel.to_string_lossy().replace('\\', "/"),
            );

            let (risk, reason, safe_to_clean) =
                match classify_subpath_localized(&rel_name, language) {
                    Some((r, why, safe)) => (r, why.to_string(), safe),
                    None => match parent_rule {
                        Some((RiskLevel::Baixo, parent_reason)) => {
                            (RiskLevel::Baixo, parent_reason.to_string(), true)
                        }
                        _ => (
                            RiskLevel::Alto,
                            unknown_subitem_reason(language).to_string(),
                            false,
                        ),
                    },
                };

            ScanSubItem {
                name: rel_name,
                path: sub_path.to_string_lossy().into_owned(),
                size_bytes: sub_stats.size_bytes,
                file_count: sub_stats.file_count,
                days_since_modified: days_since(sub_stats.latest_modified, now),
                is_dir: sub_stats.is_dir,
                risk,
                reason,
                safe_to_clean,
            }
        })
        .collect()
}

fn build_top_extensions(stats: &DirStats) -> Vec<ExtensionStat> {
    let mut entries: Vec<ExtensionStat> = stats
        .extensions
        .iter()
        .map(|(ext, (size_bytes, file_count))| ExtensionStat {
            ext: ext.clone(),
            size_bytes: *size_bytes,
            file_count: *file_count,
        })
        .collect();

    entries.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.ext.cmp(&b.ext))
    });
    entries.truncate(MAX_EXTENSIONS);
    entries
}

pub(crate) fn compute_cleanable_bytes(
    parent_risk: RiskLevel,
    total_bytes: u64,
    subitems: &[ScanSubItem],
) -> u64 {
    if matches!(parent_risk, RiskLevel::Baixo)
        && !subitems
            .iter()
            .any(|sub| matches!(sub.risk, RiskLevel::Alto))
    {
        return total_bytes;
    }
    subitems
        .iter()
        .filter(|sub| sub.safe_to_clean)
        .map(|sub| sub.size_bytes)
        .fold(0_u64, u64::saturating_add)
        .min(total_bytes)
}

pub(crate) fn summarize_unknown_subitems(
    subitems: &[ScanSubItem],
    language: AppLanguage,
) -> String {
    if subitems.is_empty() {
        return match language {
            AppLanguage::En => "Folder without a known rule.".to_string(),
            AppLanguage::PtBr => "Pasta sem regra conhecida.".to_string(),
            AppLanguage::Es => "Carpeta sin regla conocida.".to_string(),
        };
    }
    let summary_parts: Vec<String> = subitems
        .iter()
        .take(2)
        .map(|sub| format!("{} ({})", sub.name, format_human_bytes(sub.size_bytes)))
        .collect();
    let joined = summary_parts.join(", ");
    match language {
        AppLanguage::En => format!("Top subfolders: {joined}."),
        AppLanguage::PtBr => format!("Principais subpastas: {joined}."),
        AppLanguage::Es => format!("Subcarpetas principales: {joined}."),
    }
}
fn format_human_bytes(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    #[expect(clippy::cast_precision_loss, reason = "display formatting only")]
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GB", b / GIB)
    } else {
        format!("{:.0} MB", (b / MIB).max(1.0))
    }
}

#[must_use]
pub(crate) fn days_since(latest_modified: Option<SystemTime>, now: SystemTime) -> u64 {
    latest_modified
        .and_then(|mtime| now.duration_since(mtime).ok())
        .map_or(0, |duration| duration.as_secs() / SECONDS_PER_DAY)
}

fn infer_category(path: &Path) -> String {
    let text = path.to_string_lossy().to_lowercase();
    if text.contains("library/developer") {
        "developer".to_string()
    } else if text.contains("library/caches") || text.contains(".cache") {
        "caches".to_string()
    } else if text.contains("library/logs") {
        "logs".to_string()
    } else {
        "apps".to_string()
    }
}

#[must_use]
pub(crate) fn is_ignorable_io_error(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::PermissionDenied | ErrorKind::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::UNIX_EPOCH;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("macleaner_test_{label}_{nanos}"));
        fs::create_dir_all(&dir).expect("create test dir");
        dir
    }

    #[test]
    fn scanner_extracts_subfolders_extensions_and_cleanable_bytes() {
        let root = unique_temp_dir("steam_hierarchy");
        let steam = root.join("Library/Application Support/Steam");
        let common = steam.join("steamapps/common/Hades");
        let shader = steam.join("steamapps/shadercache/1145360");
        let appcache = steam.join("appcache");

        for dir in [&common, &shader, &appcache] {
            fs::create_dir_all(dir).expect("create steam subdirs");
        }

        fs::write(common.join("game.pak"), vec![0_u8; 4 * 1024 * 1024]).expect("write game");
        fs::write(shader.join("dx.shader"), vec![0_u8; 2 * 1024 * 1024]).expect("write shader");
        fs::write(appcache.join("http.bin"), vec![0_u8; 1_200_000]).expect("write appcache");

        let engine = RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root)
            .expect("parse rules");
        let output = scan_with_engine(&engine, 1, &|_| {});
        let _ = fs::remove_dir_all(&root);

        assert_eq!(output.items.len(), 1);
        let steam_item = &output.items[0];
        assert_eq!(steam_item.name, "Steam");
        assert!(steam_item
            .subitems
            .iter()
            .any(|s| s.name == "steamapps/common" && !s.safe_to_clean));
        assert!(steam_item
            .subitems
            .iter()
            .any(|s| s.name == "steamapps/shadercache" && s.safe_to_clean));
        assert!(steam_item
            .subitems
            .iter()
            .any(|s| s.name == "appcache" && s.safe_to_clean));
        assert_eq!(steam_item.cleanable_bytes, 2 * 1024 * 1024 + 1_200_000);
        assert_eq!(steam_item.top_extensions[0].ext, ".pak");
    }

    #[test]
    fn scanner_filters_by_min_mb_classifies_rules_and_skips_permission_denied() {
        let root = unique_temp_dir("jwalk_scan");
        let caches = root.join("Library/Caches");
        let dev = root.join("Library/Developer");
        let app_support = root.join("Library/Application Support");
        let dot_cache = root.join(".cache");
        let cargo_reg = root.join(".cargo/registry");

        let brew = caches.join("Homebrew");
        let small_cache = caches.join("TinyCache");
        let locked_dir = caches.join("LockedSipLike");
        let derived = dev.join("Xcode/DerivedData/MyApp");
        let slack_cache = app_support.join("Slack/Cache");
        let hf_hub = dot_cache.join("huggingface/hub");
        let mail_tcc = root.join("Library/Mail");

        for dir in [
            &brew,
            &small_cache,
            &locked_dir,
            &derived,
            &slack_cache,
            &hf_hub,
            &mail_tcc,
            &cargo_reg,
        ] {
            fs::create_dir_all(dir).expect("create dir");
        }

        fs::write(brew.join("pkg.tar.gz"), vec![0_u8; 2 * 1024 * 1024]).expect("write brew");
        fs::write(derived.join("build.o"), vec![0_u8; 3 * 1024 * 1024]).expect("write derived");
        fs::write(slack_cache.join("img.bin"), vec![0_u8; 1_500_000]).expect("write slack");
        fs::write(hf_hub.join("weights.bin"), vec![0_u8; 2_500_000]).expect("write hf");
        fs::write(cargo_reg.join("crate.crate"), vec![0_u8; 1_800_000]).expect("write cargo");
        fs::write(small_cache.join("tiny.bin"), vec![0_u8; 200_000]).expect("write tiny");
        fs::write(mail_tcc.join("mail.mbox"), vec![0_u8; 5 * 1024 * 1024]).expect("write mail");

        let mut perms = fs::metadata(&locked_dir).expect("meta").permissions();
        perms.set_mode(0o000);
        fs::set_permissions(&locked_dir, perms).expect("lock dir");

        let toml = include_str!("../rules/known.toml");
        let engine = RuleEngine::from_toml_str(toml, &root).expect("parse rules");
        let output = scan_with_engine(&engine, 1, &|_| {});

        let mut restore = fs::metadata(&locked_dir).expect("meta").permissions();
        restore.set_mode(0o755);
        let _ = fs::set_permissions(&locked_dir, restore);
        let _ = fs::remove_dir_all(&root);

        assert!(output.skipped_permission_count >= 1);
        let ids: Vec<&str> = output
            .items
            .iter()
            .filter_map(|item| item.rule_id.as_deref())
            .collect();
        assert_eq!(
            ids,
            vec![
                "xcode-derived-data",
                "huggingface-hub",
                "homebrew",
                "cargo-registry",
                "slack-cache"
            ]
        );
        assert!(output
            .items
            .iter()
            .all(|item| item.size_bytes >= BYTES_PER_MIB));
        assert_eq!(output.items[0].days_since_modified, 0);
    }

    #[test]
    fn disk_health_reads_valid_macos_volume() {
        let health = read_disk_health();
        assert!(health.total_bytes > 0);
        assert!(health.available_bytes <= health.total_bytes);
        assert!(health.used_percent <= 100);
    }

    #[test]
    fn trash_refuses_protected_paths() {
        let root = unique_temp_dir("protected");
        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");

        let result =
            move_items_to_trash(&engine, &["/System/Library".to_string()], &HashMap::new());
        let _ = fs::remove_dir_all(&root);

        assert!(result.trashed_paths.is_empty());
        assert_eq!(result.failed_paths.len(), 1);
    }

    #[test]
    fn trash_refuses_ancestors_outside_home_relative_and_symlinks() {
        let root = unique_temp_dir("trash_boundaries");
        let caches = root.join("Library/Caches");
        let mail = root.join("Library/Mail");
        let desktop = root.join("Desktop/important.txt");
        fs::create_dir_all(&caches).expect("create caches");
        fs::create_dir_all(&mail).expect("create mail");
        fs::create_dir_all(desktop.parent().expect("desktop dir")).expect("create desktop");
        fs::write(&desktop, b"keep").expect("write desktop file");

        let evil_link = caches.join("evil_link");
        std::os::unix::fs::symlink(&mail, &evil_link).expect("create symlink");

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");

        let targets = vec![
            root.join("Library").to_string_lossy().into_owned(),
            caches.to_string_lossy().into_owned(),
            desktop.to_string_lossy().into_owned(),
            evil_link.to_string_lossy().into_owned(),
            "../relative/path".to_string(),
        ];

        let result = move_items_to_trash(&engine, &targets, &HashMap::new());
        let _ = fs::remove_dir_all(&root);

        assert!(result.trashed_paths.is_empty());
        assert_eq!(result.failed_paths.len(), targets.len());
    }

    #[test]
    fn nested_rule_split_clamps_parent_and_sparse_zero_block_is_zero() {
        let root = unique_temp_dir("split_and_sparse");
        let xcode = root.join("Library/Developer/Xcode");
        let derived = xcode.join("DerivedData/App");
        let archives = xcode.join("Archives/2026");
        let userdata = xcode.join("UserData");
        let sparse_dir = root.join("Library/Caches/SparseTest");

        for dir in [&derived, &archives, &userdata, &sparse_dir] {
            fs::create_dir_all(dir).expect("create dir");
        }
        fs::write(derived.join("a.o"), vec![1_u8; 2 * 1024 * 1024]).expect("write derived");
        fs::write(archives.join("b.xcarchive"), vec![1_u8; 2 * 1024 * 1024])
            .expect("write archives");
        fs::write(userdata.join("c.plist"), vec![1_u8; 2 * 1024 * 1024]).expect("write userdata");

        let sparse_file = fs::File::create(sparse_dir.join("Docker.raw")).expect("create sparse");
        sparse_file
            .set_len(100 * 1024 * 1024)
            .expect("set sparse length");
        drop(sparse_file);

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");
        let output = scan_with_engine(&engine, 1, &|_| {});
        let _ = fs::remove_dir_all(&root);

        let xcode_parent = output
            .items
            .iter()
            .find(|item| item.path.ends_with("/Library/Developer/Xcode"))
            .expect("xcode parent present");
        assert_eq!(xcode_parent.risk, RiskLevel::Alto);
        assert!(!xcode_parent.selected);
        assert_eq!(xcode_parent.cleanable_bytes, 0);

        assert!(
            !output
                .items
                .iter()
                .any(|item| item.path.ends_with("/SparseTest")),
            "0-block sparse file should not inflate scan size"
        );
    }

    #[test]
    fn stress_scan_handles_thousands_of_nested_files_fast() {
        let root = unique_temp_dir("stress_2k");
        let cache_root = root.join("Library/Caches/HeavyStressApp");
        for bucket_idx in 0..20 {
            let sub = cache_root.join(format!("shard_{bucket_idx}/nested"));
            fs::create_dir_all(&sub).expect("create shard");
            for file_idx in 0..100 {
                fs::write(sub.join(format!("f_{file_idx}.bin")), [0_u8; 1024]).expect("write file");
            }
        }

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");
        let output = scan_with_engine(&engine, 1, &|_| {});
        let _ = fs::remove_dir_all(&root);

        assert_eq!(output.items.len(), 1);
        assert_eq!(output.items[0].file_count, 2000);
        assert_eq!(output.items[0].size_bytes, 2000 * 1024);
    }

    #[test]
    fn validate_cleanable_target_accepts_scanned_subpath_and_blocks_escapes() {
        let root = unique_temp_dir("reveal_scope");
        let cache_dir = root.join("Library/Caches/DemoApp/sub");
        let desktop_file = root.join("Desktop/secret.txt");
        fs::create_dir_all(&cache_dir).expect("create cache dir");
        fs::create_dir_all(desktop_file.parent().expect("desktop parent"))
            .expect("create desktop dir");
        fs::write(&desktop_file, b"keep").expect("write desktop");
        let link = root.join("Library/Caches/escape_link");
        std::os::unix::fs::symlink(&desktop_file, &link).expect("create symlink");

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");

        let ok = validate_cleanable_target(&engine, &cache_dir.to_string_lossy());
        let err_desktop = validate_cleanable_target(&engine, &desktop_file.to_string_lossy());
        let err_link = validate_cleanable_target(&engine, &link.to_string_lossy());
        let err_system = validate_cleanable_target(&engine, "/System/Library");

        let _ = fs::remove_dir_all(&root);
        assert!(ok.is_ok());
        assert!(err_desktop.is_err());
        assert!(err_link.is_err());
        assert!(err_system.is_err());
    }

    #[test]
    fn scanner_prunes_allowlisted_folders_and_subfolders() {
        let root = unique_temp_dir("allowlist_prune");
        let steam = root.join("Library/Application Support/Steam");
        let steam_common = steam.join("steamapps/common");
        let slack = root.join("Library/Application Support/Slack/Cache");
        let brew = root.join("Library/Caches/Homebrew");

        for dir in [&steam_common, &slack, &brew] {
            fs::create_dir_all(dir).expect("create test dirs");
        }
        fs::write(steam_common.join("game.bin"), vec![0_u8; 3 * 1024 * 1024]).expect("write steam");
        fs::write(slack.join("cache.bin"), vec![0_u8; 2 * 1024 * 1024]).expect("write slack");
        fs::write(brew.join("pkg.tar"), vec![0_u8; 2 * 1024 * 1024]).expect("write brew");

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");
        let ignored = vec![steam.clone(), slack.clone()];
        let output = scan_with_engine_and_ignored(&engine, &ignored, 1, &|_| {});
        let _ = fs::remove_dir_all(&root);

        assert_eq!(output.items.len(), 1);
        assert_eq!(output.items[0].rule_id.as_deref(), Some("homebrew"));
    }

    #[test]
    fn dir_disk_size_measures_files_dirs_and_skips_symlinks() {
        let root = unique_temp_dir("dir_disk_size");
        let nested = root.join("sub/.hidden");
        fs::create_dir_all(&nested).expect("create nested dir");

        let file_a = root.join("a.bin");
        let file_b = nested.join("b.bin");
        fs::write(&file_a, vec![1_u8; 4096]).expect("write a");
        fs::write(&file_b, vec![2_u8; 8192]).expect("write b");

        let link_file = root.join("link.bin");
        std::os::unix::fs::symlink(&file_a, &link_file).expect("symlink file");

        assert_eq!(dir_disk_size(&file_a), 4096);
        assert_eq!(dir_disk_size(&link_file), 0);
        assert_eq!(dir_disk_size(&root), 4096 + 8192);
        assert_eq!(dir_disk_size(&root.join("missing")), 0);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn validate_cleanable_target_rejects_trailing_slash_symlink_and_symlinked_root() {
        let root = unique_temp_dir("symlink_hardening");
        let real_target = root.join("Desktop/secret_dir");
        let secret_child = real_target.join("nested");
        fs::create_dir_all(&secret_child).expect("create secret dir");
        fs::create_dir_all(root.join("Library")).expect("create Library");

        let caches_link = root.join("Library/Caches");
        std::os::unix::fs::symlink(&real_target, &caches_link).expect("symlink Caches");

        let app_support = root.join("Library/Application Support");
        fs::create_dir_all(&app_support).expect("create app support");
        let dir_link = app_support.join("link_dir");
        std::os::unix::fs::symlink(&real_target, &dir_link).expect("symlink dir");

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");

        let trailing_slash_link = format!("{}/", dir_link.to_string_lossy());
        assert!(validate_cleanable_target(&engine, &trailing_slash_link).is_err());

        let via_symlinked_root = caches_link.join("nested").to_string_lossy().into_owned();
        assert!(validate_cleanable_target(&engine, &via_symlinked_root).is_err());

        let parent_dir_traversal = format!("{}/../Desktop", app_support.to_string_lossy());
        assert!(validate_cleanable_target(&engine, &parent_dir_traversal).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn hardlink_deduplication_counts_linked_file_once() {
        let root = unique_temp_dir("hardlink_dedup");
        let target_dir = root.join("Library/Caches/HardlinkApp");
        fs::create_dir_all(&target_dir).expect("create hardlink dir");

        let original = target_dir.join("blob.bin");
        let linked = target_dir.join("blob_link.bin");
        fs::write(&original, vec![7_u8; 2 * 1024 * 1024]).expect("write blob");
        fs::hard_link(&original, &linked).expect("create hardlink");
        let expected_size = effective_file_size(&fs::metadata(&original).expect("meta"));

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");
        let output = scan_with_engine(&engine, 1, &|_| {});
        let _ = fs::remove_dir_all(&root);

        assert_eq!(output.items.len(), 1);
        assert_eq!(output.items[0].size_bytes, expected_size);
        assert_eq!(output.deduplicated_hardlinks, 1);
        assert_eq!(output.hardlink_saved_bytes, expected_size);

        let summary = summarize_raw(output, false);
        assert_eq!(summary.deduplicated_hardlinks, 1);
        assert_eq!(summary.hardlink_saved_bytes, expected_size);
    }

    #[cfg(unix)]
    #[test]
    fn hardlink_deduplication_deduplicates_across_parallel_workers() {
        let root = unique_temp_dir("hardlink_cross_worker");
        let cache_dir = root.join("Library/Caches/CrossWorkerApp");
        let npm_dir = root.join(".npm");
        fs::create_dir_all(&cache_dir).expect("create cache dir");
        fs::create_dir_all(&npm_dir).expect("create npm dir");

        let original = cache_dir.join("shared.bin");
        let cross_link = npm_dir.join("shared_link.bin");
        fs::write(&original, vec![9_u8; 2 * 1024 * 1024]).expect("write shared blob");
        fs::hard_link(&original, &cross_link).expect("create cross-root hardlink");
        let expected_size = effective_file_size(&fs::metadata(&original).expect("meta"));

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");
        let output = scan_with_engine(&engine, 1, &|_| {});
        let _ = fs::remove_dir_all(&root);

        assert_eq!(output.deduplicated_hardlinks, 1);
        assert_eq!(output.hardlink_saved_bytes, expected_size);
        let total_reported: u64 = output.items.iter().map(|item| item.size_bytes).sum();
        assert_eq!(total_reported, expected_size);
    }

    #[cfg(unix)]
    #[test]
    fn hardlink_cross_worker_keeps_subitems_and_safe_bytes_within_totals() {
        let root = unique_temp_dir("hardlink_subitem_bounds");
        let cache_dir = root.join("Library/Caches/AlphaCache");
        let app_cache_sub = root.join("Library/Application Support/UnknownApp/Cache");
        let app_data_sub = root.join("Library/Application Support/UnknownApp/data");
        for dir in [&cache_dir, &app_cache_sub, &app_data_sub] {
            fs::create_dir_all(dir).expect("create dir");
        }

        let shared_orig = cache_dir.join("shared.bin");
        let shared_link = app_cache_sub.join("shared_link.bin");
        let keep_file = app_data_sub.join("keep.dat");
        fs::write(&shared_orig, vec![5_u8; 4 * 1024 * 1024]).expect("write shared");
        fs::hard_link(&shared_orig, &shared_link).expect("create cross-worker hardlink");
        fs::write(&keep_file, vec![3_u8; 2 * 1024 * 1024]).expect("write keep");

        let shared_size = effective_file_size(&fs::metadata(&shared_orig).expect("meta shared"));
        let keep_size = effective_file_size(&fs::metadata(&keep_file).expect("meta keep"));

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");
        let output = scan_with_engine(&engine, 1, &|_| {});
        let _ = fs::remove_dir_all(&root);

        assert_eq!(output.deduplicated_hardlinks, 1);
        assert_eq!(output.hardlink_saved_bytes, shared_size);

        let unknown = output
            .items
            .iter()
            .find(|item| item.name == "UnknownApp")
            .expect("UnknownApp item present");
        assert_eq!(unknown.size_bytes, keep_size);
        assert_eq!(unknown.file_count, 1);
        for sub in &unknown.subitems {
            assert!(
                sub.size_bytes <= unknown.size_bytes,
                "subitem {} ({}) must not exceed item size ({})",
                sub.name,
                sub.size_bytes,
                unknown.size_bytes
            );
        }
        assert!(
            unknown.cleanable_bytes <= unknown.size_bytes,
            "cleanable_bytes ({}) must not exceed item size ({})",
            unknown.cleanable_bytes,
            unknown.size_bytes
        );
        assert!(
            unknown.top_extensions.iter().all(|ext| ext.ext != ".bin"),
            "deduplicated .bin extension should be decremented out of top_extensions"
        );

        let summary = summarize_raw(output, false);
        assert!(
            summary.safe_bytes <= summary.total_bytes,
            "safe_bytes ({}) must not exceed total_bytes ({})",
            summary.safe_bytes,
            summary.total_bytes
        );
    }

    #[test]
    fn overlapping_roots_and_direct_targets_are_deduplicated() {
        let root = unique_temp_dir("overlap_roots");
        let nested_root_app = root.join("Library/Caches/Nested/DeepApp");
        let direct_parent = root.join(".npm");
        let direct_nested = direct_parent.join("_cacache");
        fs::create_dir_all(&nested_root_app).expect("create nested root app");
        fs::create_dir_all(&direct_nested).expect("create nested direct");

        let f1 = nested_root_app.join("a.bin");
        let f2 = direct_nested.join("b.bin");
        fs::write(&f1, vec![1_u8; 2 * 1024 * 1024]).expect("write f1");
        fs::write(&f2, vec![2_u8; 2 * 1024 * 1024]).expect("write f2");
        let s1 = effective_file_size(&fs::metadata(&f1).expect("meta f1"));
        let s2 = effective_file_size(&fs::metadata(&f2).expect("meta f2"));

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");
        let orphans = InstalledAppsIndex::default();
        let output = scan_roots_and_direct_localized(
            &engine,
            &[
                root.join("Library/Caches/Nested"),
                root.join("Library/Caches"),
            ],
            &[direct_nested, direct_parent],
            &[],
            1,
            AppLanguage::En,
            &orphans,
            &|_| {},
        );
        let _ = fs::remove_dir_all(&root);

        let total: u64 = output.items.iter().map(|i| i.size_bytes).sum();
        assert_eq!(
            total,
            s1 + s2,
            "overlapping roots/directs must not double-count"
        );
    }

    #[test]
    fn known_rules_and_subpaths_localize_across_all_languages() {
        let root = unique_temp_dir("localize_all");
        let brew = root.join("Library/Caches/Homebrew");
        let steam_common = root.join("Library/Application Support/Steam/steamapps/common/Game");
        let steam_shader = root.join("Library/Application Support/Steam/steamapps/shadercache/1");
        for dir in [&brew, &steam_common, &steam_shader] {
            fs::create_dir_all(dir).expect("create dir");
        }
        fs::write(brew.join("pkg.tar"), vec![1_u8; 2 * 1024 * 1024]).expect("write brew");
        fs::write(steam_common.join("g.pak"), vec![1_u8; 2 * 1024 * 1024]).expect("write game");
        fs::write(steam_shader.join("s.bin"), vec![1_u8; 2 * 1024 * 1024]).expect("write shader");

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");
        let en = scan_with_engine_localized(&engine, &[], 1, AppLanguage::En, &|_| {});
        let pt = scan_with_engine_localized(&engine, &[], 1, AppLanguage::PtBr, &|_| {});
        let es = scan_with_engine_localized(&engine, &[], 1, AppLanguage::Es, &|_| {});
        let _ = fs::remove_dir_all(&root);

        let brew_reason = |out: &RawScanOutput| {
            out.items
                .iter()
                .find(|i| i.rule_id.as_deref() == Some("homebrew"))
                .expect("homebrew item")
                .reason
                .clone()
        };
        let shader_reason = |out: &RawScanOutput| {
            out.items
                .iter()
                .find(|i| i.name == "Steam")
                .expect("steam item")
                .subitems
                .iter()
                .find(|s| s.name == "steamapps/shadercache")
                .expect("shader subitem")
                .reason
                .clone()
        };

        assert_ne!(brew_reason(&en), brew_reason(&pt));
        assert_ne!(brew_reason(&en), brew_reason(&es));
        assert_ne!(brew_reason(&pt), brew_reason(&es));

        assert_ne!(shader_reason(&en), shader_reason(&pt));
        assert_ne!(shader_reason(&en), shader_reason(&es));
        assert_ne!(shader_reason(&pt), shader_reason(&es));
    }

    #[test]
    fn orphan_app_folders_are_tagged_and_localized() {
        let root = unique_temp_dir("orphan_tag");
        let orphan_cache = root.join("Library/Caches/com.oldvendor.deletedapp");
        let orphan_support = root.join("Library/Application Support/com.oldvendor.deletedapp");
        fs::create_dir_all(&orphan_cache).expect("create orphan cache");
        fs::create_dir_all(&orphan_support).expect("create orphan support");
        fs::write(orphan_cache.join("cache.dat"), vec![1_u8; 2 * 1024 * 1024])
            .expect("write orphan cache");
        fs::write(orphan_support.join("data.dat"), vec![1_u8; 2 * 1024 * 1024])
            .expect("write orphan support");

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");
        let roots = default_scan_roots(engine.home_dir());
        let direct = default_direct_targets(engine.home_dir());
        let empty_index = InstalledAppsIndex::default();
        let output_empty = scan_roots_and_direct_localized(
            &engine,
            &roots,
            &direct,
            &[],
            1,
            AppLanguage::En,
            &empty_index,
            &|_| {},
        );
        assert!(
            output_empty.items.iter().all(|i| !i.is_orphan_app),
            "empty installed apps index must fail closed and tag no orphans"
        );

        let apps_dir = root.join("Applications");
        let sample_app = apps_dir.join("ExistingApp.app/Contents");
        fs::create_dir_all(&sample_app).expect("create sample app");
        fs::write(
            sample_app.join("Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.example.existingapp</string>
<key>CFBundleName</key><string>ExistingApp</string>
</dict></plist>"#,
        )
        .expect("write sample plist");
        let populated_index = InstalledAppsIndex::build_from_dirs(&[apps_dir]);

        let output = scan_roots_and_direct_localized(
            &engine,
            &roots,
            &direct,
            &[],
            1,
            AppLanguage::En,
            &populated_index,
            &|_| {},
        );
        let _ = fs::remove_dir_all(&root);

        let cache_item = output
            .items
            .iter()
            .find(|i| i.path.contains("Library/Caches/com.oldvendor.deletedapp"))
            .expect("orphan cache item");
        assert!(cache_item.is_orphan_app);
        assert_eq!(cache_item.category, "orphan");
        assert_eq!(cache_item.risk, RiskLevel::Baixo);
        assert!(
            !cache_item.selected,
            "heuristic orphan cache match must require explicit user opt-in"
        );
        assert_eq!(cache_item.reason, "Leftover data from an uninstalled app.");

        let support_item = output
            .items
            .iter()
            .find(|i| {
                i.path
                    .contains("Library/Application Support/com.oldvendor.deletedapp")
            })
            .expect("orphan support item");
        assert!(support_item.is_orphan_app);
        assert_eq!(support_item.category, "orphan");
        assert_eq!(support_item.risk, RiskLevel::Medio);
        assert!(!support_item.selected);
        assert_eq!(
            support_item.reason,
            "Leftover data from an uninstalled app."
        );
    }

    #[test]
    fn fast_profile_scans_caches_and_skips_application_support_and_developer() {
        let root = unique_temp_dir("scan_profiles");
        let brew = root.join("Library/Caches/Homebrew");
        let logs = root.join("Library/Logs");
        let cargo_reg = root.join(".cargo/registry");
        let slack_cache = root.join("Library/Application Support/Slack/Cache");
        let derived = root.join("Library/Developer/Xcode/DerivedData/MyApp");
        let ollama = root.join(".ollama/models");

        for dir in [&brew, &logs, &cargo_reg, &slack_cache, &derived, &ollama] {
            fs::create_dir_all(dir).expect("create profile test dir");
        }
        fs::write(brew.join("pkg.tar"), vec![1_u8; 2 * 1024 * 1024]).expect("write brew");
        fs::write(logs.join("app.log"), vec![1_u8; 2 * 1024 * 1024]).expect("write logs");
        fs::write(cargo_reg.join("crate.crate"), vec![1_u8; 2 * 1024 * 1024]).expect("write cargo");
        fs::write(slack_cache.join("img.bin"), vec![1_u8; 2 * 1024 * 1024]).expect("write slack");
        fs::write(derived.join("build.o"), vec![1_u8; 2 * 1024 * 1024]).expect("write derived");
        fs::write(ollama.join("model.gguf"), vec![1_u8; 2 * 1024 * 1024]).expect("write ollama");

        let engine =
            RuleEngine::from_toml_str(include_str!("../rules/known.toml"), &root).expect("parse");

        let fast_out =
            scan_with_engine_profile(&engine, &[], 1, AppLanguage::En, ScanProfile::Fast, &|_| {});
        let full_out =
            scan_with_engine_profile(&engine, &[], 1, AppLanguage::En, ScanProfile::Full, &|_| {});
        let _ = fs::remove_dir_all(&root);

        let fast_ids: HashSet<&str> = fast_out
            .items
            .iter()
            .filter_map(|item| item.rule_id.as_deref())
            .collect();
        assert!(fast_ids.contains("homebrew"));
        assert!(fast_ids.contains("cargo-registry"));
        assert!(fast_out
            .items
            .iter()
            .any(|item| item.path.ends_with("/Library/Logs")));
        assert!(!fast_ids.contains("slack-cache"));
        assert!(!fast_ids.contains("xcode-derived-data"));
        assert!(!fast_ids.contains("ollama-models"));

        let full_ids: HashSet<&str> = full_out
            .items
            .iter()
            .filter_map(|item| item.rule_id.as_deref())
            .collect();
        assert!(full_ids.contains("homebrew"));
        assert!(full_ids.contains("cargo-registry"));
        assert!(full_out
            .items
            .iter()
            .any(|item| item.path.ends_with("/Library/Logs")));
        assert!(full_ids.contains("slack-cache"));
        assert!(full_ids.contains("xcode-derived-data"));
        assert!(full_ids.contains("ollama-models"));
    }
}
