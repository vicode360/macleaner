//! Tauri IPC command handlers exposed to the frontend, organized by domain.

mod scan;
mod settings;
mod system;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;
use thiserror::Error;

use crate::ai::{
    normalize_ignored_paths, validate_config, AiClassificationCache, AiClient, AiConfig, AiError,
    AppLanguage,
};
use crate::app_icons::AppIconRegistry;
use crate::rules::{sanitize_home_in_message, RuleEngine, RuleError, UserRulesStatus};
use crate::uninstaller::UninstallerSizeCache;

pub use scan::*;
pub use settings::*;
pub use system::*;

static CONFIG_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Error)]
pub enum AppError {
    #[error(transparent)]
    Rules(#[from] RuleError),
    #[error(transparent)]
    Ai(#[from] AiError),
    #[error("background task failed: {0}")]
    TaskJoin(String),
    #[error("HTTP client initialization failed: {0}")]
    HttpInit(String),
    #[error("failed to persist settings: {0}")]
    SettingsIo(String),
    #[error("update failed: {0}")]
    Update(String),
    #[error("scan already in progress")]
    ScanInProgress,
    #[error("{0}")]
    InvalidRevealPath(String),
    #[error("failed to reveal item in Finder: {0}")]
    RevealFailed(String),
    #[error("failed to manage APFS snapshots: {0}")]
    SnapshotFailed(String),
    #[error("failed to update launch at login: {0}")]
    Autostart(String),
    #[error("{0}")]
    SystemSettings(String),
    #[error("{0}")]
    DevTools(String),
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::ser::Serializer,
    {
        serializer.serialize_str(self.to_string().as_ref())
    }
}

pub(crate) struct AtomicFlagGuard {
    flag: Arc<AtomicBool>,
}

impl AtomicFlagGuard {
    pub(crate) fn try_acquire(flag: &Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self {
                flag: Arc::clone(flag),
            })
    }
}

impl Drop for AtomicFlagGuard {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::Release);
    }
}

pub struct AppState {
    pub(crate) rules: RwLock<Arc<RuleEngine>>,
    pub(crate) user_rules_path: Option<PathBuf>,
    pub(crate) user_rules_status: Mutex<UserRulesStatus>,
    pub(crate) ai_client: AiClient,
    pub(crate) ai_config: Arc<Mutex<AiConfig>>,
    pub(crate) config_path: Option<PathBuf>,
    pub(crate) config_save_lock: Arc<Mutex<()>>,
    pub(crate) ai_cache: Arc<Mutex<AiClassificationCache>>,
    pub(crate) ai_cache_path: Option<PathBuf>,
    pub(crate) ai_cache_save_lock: Arc<Mutex<()>>,
    pub(crate) last_sizes: Mutex<HashMap<String, u64>>,
    pub(crate) dev_last_sizes: Mutex<HashMap<String, u64>>,
    pub(crate) scan_in_progress: Arc<AtomicBool>,
    pub(crate) ai_refine_in_progress: Arc<AtomicBool>,
    pub(crate) scan_epoch: Arc<AtomicU64>,
    pub(crate) dev_scan_in_progress: Arc<AtomicBool>,
    pub(crate) uninstaller_scan_in_progress: Arc<AtomicBool>,
    pub(crate) folder_picker_open: Arc<AtomicBool>,
    pub(crate) low_disk_notified: AtomicBool,
    pub(crate) app_icons: Arc<AppIconRegistry>,
    pub(crate) app_icon_semaphore: Arc<tokio::sync::Semaphore>,
    pub(crate) uninstaller_size_cache: Arc<Mutex<UninstallerSizeCache>>,
    pub(crate) last_tray_language: Mutex<Option<AppLanguage>>,
}

impl AppState {
    /// Initializes shared backend state with embedded rules, persisted settings, icon registry, and AI client.
    ///
    /// # Errors
    /// Returns [`AppError`] if home directory resolution, rule parsing, or HTTP client setup fails.
    pub fn new(config_path: Option<PathBuf>, cache_dir: Option<PathBuf>) -> Result<Self, AppError> {
        let user_rules_path = config_path
            .as_deref()
            .and_then(Path::parent)
            .map(|dir| dir.join("user_rules.toml"));
        let (rules_engine, user_rules_status) =
            RuleEngine::load_with_user_rules(user_rules_path.as_deref())?;
        if let Some(ref err) = user_rules_status.error {
            let sanitized = sanitize_home_in_message(err, rules_engine.home_dir(), None);
            log::warn!(
                "Failed to parse user_rules.toml; falling back to built-in rules: {sanitized}"
            );
        } else if user_rules_status.custom_rule_count > 0 {
            log::info!(
                "Loaded {} custom rules from user_rules.toml",
                user_rules_status.custom_rule_count
            );
        }
        let rules = RwLock::new(Arc::new(rules_engine));
        let ai_client = AiClient::new().map_err(|err| AppError::HttpInit(err.to_string()))?;
        let initial_config = config_path
            .as_deref()
            .and_then(load_persisted_config)
            .unwrap_or_default();
        let ai_cache_path = config_path
            .as_deref()
            .and_then(Path::parent)
            .map(|dir| dir.join("ai_cache.json"));
        let initial_cache = ai_cache_path
            .as_deref()
            .map(AiClassificationCache::load)
            .unwrap_or_default();

        Ok(Self {
            rules,
            user_rules_path,
            user_rules_status: Mutex::new(user_rules_status),
            ai_client,
            ai_config: Arc::new(Mutex::new(initial_config)),
            config_path,
            config_save_lock: Arc::new(Mutex::new(())),
            ai_cache: Arc::new(Mutex::new(initial_cache)),
            ai_cache_path,
            ai_cache_save_lock: Arc::new(Mutex::new(())),
            last_sizes: Mutex::new(HashMap::new()),
            dev_last_sizes: Mutex::new(HashMap::new()),
            scan_in_progress: Arc::new(AtomicBool::new(false)),
            ai_refine_in_progress: Arc::new(AtomicBool::new(false)),
            scan_epoch: Arc::new(AtomicU64::new(0)),
            dev_scan_in_progress: Arc::new(AtomicBool::new(false)),
            uninstaller_scan_in_progress: Arc::new(AtomicBool::new(false)),
            folder_picker_open: Arc::new(AtomicBool::new(false)),
            low_disk_notified: AtomicBool::new(false),
            app_icons: Arc::new(AppIconRegistry::new(cache_dir)),
            app_icon_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            uninstaller_size_cache: Arc::new(Mutex::new(UninstallerSizeCache::default())),
            last_tray_language: Mutex::new(None),
        })
    }

    pub(crate) fn current_rules(&self) -> Arc<RuleEngine> {
        Arc::clone(
            &self
                .rules
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

pub(crate) fn reveal_path_in_finder(path: &Path) -> Result<(), AppError> {
    let status = Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .status()
        .map_err(|err| AppError::RevealFailed(err.to_string()))?;
    if !status.success() {
        return Err(AppError::RevealFailed(format!(
            "open exited with status {status}"
        )));
    }
    Ok(())
}

fn evict_ai_cache_paths(state: &AppState, removed_paths: &[String]) -> bool {
    if removed_paths.is_empty() {
        return false;
    }
    let mut cache = state
        .ai_cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for removed in removed_paths {
        cache.remove_path(removed);
    }
    true
}

pub(crate) fn persist_ai_cache_serialized(
    cache: &Mutex<AiClassificationCache>,
    save_lock: &Mutex<()>,
    cache_path: &Path,
) -> std::io::Result<()> {
    let _io_guard = save_lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let snapshot = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    snapshot.save(cache_path)
}

pub(crate) fn persist_ai_cache_async(state: &AppState) {
    let Some(cache_path) = state.ai_cache_path.clone() else {
        return;
    };
    let cache = Arc::clone(&state.ai_cache);
    let save_lock = Arc::clone(&state.ai_cache_save_lock);
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = persist_ai_cache_serialized(&cache, &save_lock, &cache_path) {
            log::warn!("Failed to persist AI classification cache: {err}");
        }
    });
}

pub(crate) fn persist_config_serialized(
    ai_config: &Mutex<AiConfig>,
    save_lock: &Mutex<()>,
    config_path: &Path,
) -> Result<(), AppError> {
    let _io_guard = save_lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let snapshot = ai_config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    save_persisted_config(config_path, &snapshot)
}

pub(crate) fn persist_config_async(state: &AppState) {
    let Some(config_path) = state.config_path.clone() else {
        return;
    };
    let ai_config = Arc::clone(&state.ai_config);
    let save_lock = Arc::clone(&state.config_save_lock);
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = persist_config_serialized(&ai_config, &save_lock, &config_path) {
            log::warn!("Failed to persist settings: {err}");
        }
    });
}

fn invalidate_uninstaller_size_cache(state: &AppState, removed_paths: &[String]) {
    if removed_paths.is_empty() {
        return;
    }
    let mut size_cache = state
        .uninstaller_size_cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for removed in removed_paths {
        size_cache.remove_prefix(Path::new(removed));
    }
}

/// Shared post-hook after user files are moved to Trash.
///
/// Bumps `scan_epoch`, reconciles cached scan/dev sizes, invalidates uninstaller size cache,
/// evicts AI classification cache entries asynchronously, and refreshes tray disk telemetry.
pub(crate) fn on_paths_trashed(
    app: &tauri::AppHandle,
    state: &AppState,
    removed_paths: &[String],
    freed_bytes: u64,
) {
    if removed_paths.is_empty() {
        return;
    }
    state.scan_epoch.fetch_add(1, Ordering::AcqRel);
    crate::dev_commands::reconcile_removed_paths(state, removed_paths, freed_bytes);
    invalidate_uninstaller_size_cache(state, removed_paths);
    if evict_ai_cache_paths(state, removed_paths) {
        persist_ai_cache_async(state);
    }
    let _ = crate::sync_tray_disk_status(app);
}

fn load_persisted_config(path: &Path) -> Option<AiConfig> {
    let raw = fs::read(path).ok()?;
    let mut parsed: AiConfig = serde_json::from_slice(&raw).ok()?;
    if parsed.timeout_ms < 15_000 {
        parsed.timeout_ms = 20_000;
    }
    parsed.ignored_paths = normalize_ignored_paths(&parsed.ignored_paths);
    validate_config(&parsed).ok()?;
    Some(parsed)
}

pub(crate) fn save_persisted_config(path: &Path, config: &AiConfig) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| AppError::SettingsIo(err.to_string()))?;
    }
    let payload =
        serde_json::to_vec_pretty(config).map_err(|err| AppError::SettingsIo(err.to_string()))?;
    let seq = CONFIG_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        "{}.{}.{seq}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("settings.json"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    if let Err(err) = fs::write(&tmp_path, payload) {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::SettingsIo(err.to_string()));
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::SettingsIo(err.to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{AiCacheKey, AiClassification, AiProvider};
    use crate::rules::RiskLevel;

    #[test]
    fn atomic_flag_guard_prevents_concurrent_scans_and_releases_on_drop() {
        let flag = Arc::new(AtomicBool::new(false));
        let first = AtomicFlagGuard::try_acquire(&flag).expect("first acquires");
        assert!(AtomicFlagGuard::try_acquire(&flag).is_none());
        drop(first);
        assert!(AtomicFlagGuard::try_acquire(&flag).is_some());
    }

    #[test]
    fn invalidate_ai_cache_paths_evicts_and_persists_ai_cache_json() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "macleaner_cmd_cache_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&base).expect("create temp base");

        let config_path = base.join("settings.json");
        let state = AppState::new(Some(config_path), None).expect("init state");
        let target_path = "/Users/tester/Library/Application Support/RemovedApp";
        let kept_path = "/Users/tester/Library/Application Support/KeptApp";

        {
            let mut cache = state
                .ai_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for path in [target_path, kept_path] {
                cache.insert(
                    AiCacheKey {
                        folder_path: path,
                        language: AppLanguage::En,
                        provider: AiProvider::Ollama,
                        model: "qwen3:8b",
                        size_bytes: 1024,
                        file_count: 2,
                    },
                    AiClassification {
                        risk: RiskLevel::Medio,
                        reason: "Test entry.".to_string(),
                        subfolders: vec![],
                    },
                );
            }
        }

        assert!(evict_ai_cache_paths(&state, &[target_path.to_string()]));
        let cache_path = state.ai_cache_path.as_deref().expect("cache path");
        persist_ai_cache_serialized(&state.ai_cache, &state.ai_cache_save_lock, cache_path)
            .expect("persist ai_cache.json");

        let cache_file = base.join("ai_cache.json");
        assert!(cache_file.exists(), "ai_cache.json should be persisted");
        let reloaded = AiClassificationCache::load(&cache_file);
        assert!(reloaded
            .get(AiCacheKey {
                folder_path: target_path,
                language: AppLanguage::En,
                provider: AiProvider::Ollama,
                model: "qwen3:8b",
                size_bytes: 1024,
                file_count: 2,
            })
            .is_none());
        assert!(reloaded
            .get(AiCacheKey {
                folder_path: kept_path,
                language: AppLanguage::En,
                provider: AiProvider::Ollama,
                model: "qwen3:8b",
                size_bytes: 1024,
                file_count: 2,
            })
            .is_some());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn invalidate_uninstaller_size_cache_evicts_removed_prefixes() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "macleaner_cmd_size_cache_{}_{nanos}",
            std::process::id()
        ));
        let app_dir = base.join("Sample.app");
        let kept_dir = base.join("Kept.app");
        fs::create_dir_all(&app_dir).expect("create app dir");
        fs::create_dir_all(&kept_dir).expect("create kept dir");

        let mtime_app = fs::metadata(&app_dir)
            .expect("meta app")
            .modified()
            .expect("mtime")
            .duration_since(std::time::UNIX_EPOCH)
            .expect("epoch")
            .as_secs();
        let mtime_kept = fs::metadata(&kept_dir)
            .expect("meta kept")
            .modified()
            .expect("mtime")
            .duration_since(std::time::UNIX_EPOCH)
            .expect("epoch")
            .as_secs();

        let state = AppState::new(None, None).expect("init state");
        {
            let mut cache = state
                .uninstaller_size_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            cache.insert(app_dir.clone(), mtime_app, 4096);
            cache.insert(kept_dir.clone(), mtime_kept, 8192);
        }

        invalidate_uninstaller_size_cache(&state, &[app_dir.to_string_lossy().into_owned()]);

        let cache = state
            .uninstaller_size_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(cache.get_if_fresh(&app_dir), None);
        assert_eq!(cache.get_if_fresh(&kept_dir), Some(8192));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn save_persisted_config_and_ai_cache_clean_up_tmp_files_when_rename_fails() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "macleaner_tmp_cleanup_{}_{nanos}",
            std::process::id()
        ));
        let blocking_dir = base.join("settings.json");
        fs::create_dir_all(blocking_dir.join("child")).expect("create non-empty dir at target");

        assert!(
            save_persisted_config(&blocking_dir, &AiConfig::default()).is_err(),
            "rename onto non-empty dir must fail"
        );
        let cache = AiClassificationCache::default();
        assert!(
            cache.save(&blocking_dir).is_err(),
            "ai cache rename onto non-empty dir must fail"
        );

        let leftover_tmps: Vec<_> = fs::read_dir(&base)
            .expect("read base dir")
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        let _ = fs::remove_dir_all(&base);

        assert!(
            leftover_tmps.is_empty(),
            "failed renames must clean up .tmp files, found: {leftover_tmps:?}"
        );
    }

    #[test]
    fn persist_config_serialized_writes_latest_snapshot_under_lock() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "macleaner_serialized_cfg_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&base).expect("create temp base");
        let cfg_path = base.join("settings.json");

        let config_lock = Arc::new(Mutex::new(AiConfig {
            min_mb: 10,
            ..AiConfig::default()
        }));
        let save_lock = Arc::new(Mutex::new(()));

        // Hold save_lock while updating in-memory config to newer value
        let held = save_lock.lock().expect("hold save lock");
        let cfg_clone = Arc::clone(&config_lock);
        let save_clone = Arc::clone(&save_lock);
        let path_clone = cfg_path.clone();
        let writer = std::thread::spawn(move || {
            persist_config_serialized(&cfg_clone, &save_clone, &path_clone)
        });

        {
            let mut cfg = config_lock.lock().expect("lock cfg");
            cfg.min_mb = 42;
        }
        drop(held);

        writer
            .join()
            .expect("join writer")
            .expect("serialized save succeeds");

        let reloaded = load_persisted_config(&cfg_path).expect("reload settings");
        let _ = fs::remove_dir_all(&base);
        assert_eq!(reloaded.min_mb, 42);
    }
}
