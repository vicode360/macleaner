//! Tauri IPC command handlers exposed to the frontend.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{Manager, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_updater::UpdaterExt;
use thiserror::Error;

use crate::ai::{
    normalize_ignored_paths, validate_config, AiCacheKey, AiClassification, AiClassificationCache,
    AiClient, AiConfig, AiError, AiExtensionEvidence, AiMetadataInput, AiProvider, AiStatus,
    AiSubfolderEvidence, AppLanguage, BatchAiItem,
};
use crate::rules::{
    classify_subpath, classify_subpath_localized, normalize_path, paths_equal_platform,
    sanitize_home_in_message, RiskLevel, RuleEngine, RuleError, UserRulesStatus,
    USER_RULES_TEMPLATE,
};
use crate::scanner::{
    compute_cleanable_bytes, move_items_to_trash, orphan_reason, read_disk_health,
    sanitize_relative_path, scan_with_engine_profile, summarize_raw, summarize_unknown_subitems,
    unknown_subitem_reason, validate_cleanable_target, DiskHealth, ScanEvent, ScanItem,
    ScanSummary, TrashResult,
};
use crate::snapshots::{
    delete_local_snapshots, list_local_snapshots, SnapshotDeleteResult, SnapshotListResult,
};
use crate::uninstaller::{
    list_installed_apps as run_list_installed_apps, uninstall_app as run_uninstall_app,
    validate_uninstaller_reveal_target, InstalledAppEntry, UninstallResult,
};

const MAX_AI_BATCH_ITEMS: usize = 8;
static CONFIG_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiRefineResult {
    pub ai_available: bool,
    pub updated_items: Vec<ScanItem>,
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "event",
    content = "data"
)]
pub enum UpdateInstallEvent {
    Checking,
    Downloading {
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    Installing,
    Restarting,
}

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

struct ScanGuard {
    flag: Arc<AtomicBool>,
}

impl ScanGuard {
    fn try_acquire(flag: &Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self {
                flag: Arc::clone(flag),
            })
    }
}

impl Drop for ScanGuard {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::Release);
    }
}

pub struct AppState {
    pub(crate) rules: RwLock<Arc<RuleEngine>>,
    pub(crate) user_rules_path: Option<PathBuf>,
    pub(crate) user_rules_status: Mutex<UserRulesStatus>,
    pub(crate) ai_client: AiClient,
    pub(crate) ai_config: Mutex<AiConfig>,
    pub(crate) config_path: Option<PathBuf>,
    pub(crate) ai_cache: Mutex<AiClassificationCache>,
    pub(crate) ai_cache_path: Option<PathBuf>,
    pub(crate) last_sizes: Mutex<HashMap<String, u64>>,
    pub(crate) dev_last_sizes: Mutex<HashMap<String, u64>>,
    pub(crate) scan_in_progress: Arc<AtomicBool>,
    pub(crate) ai_refine_in_progress: Arc<AtomicBool>,
    pub(crate) scan_epoch: Arc<AtomicU64>,
    pub(crate) dev_scan_in_progress: Arc<AtomicBool>,
    pub(crate) folder_picker_open: Arc<AtomicBool>,
    pub(crate) low_disk_notified: AtomicBool,
}

impl AppState {
    /// Initializes shared backend state with embedded rules, persisted settings, and AI client.
    ///
    /// # Errors
    /// Returns [`AppError`] if home directory resolution, rule parsing, or HTTP client setup fails.
    pub fn new(config_path: Option<PathBuf>) -> Result<Self, AppError> {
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
            ai_config: Mutex::new(initial_config),
            config_path,
            ai_cache: Mutex::new(initial_cache),
            ai_cache_path,
            last_sizes: Mutex::new(HashMap::new()),
            dev_last_sizes: Mutex::new(HashMap::new()),
            scan_in_progress: Arc::new(AtomicBool::new(false)),
            ai_refine_in_progress: Arc::new(AtomicBool::new(false)),
            scan_epoch: Arc::new(AtomicU64::new(0)),
            dev_scan_in_progress: Arc::new(AtomicBool::new(false)),
            folder_picker_open: Arc::new(AtomicBool::new(false)),
            low_disk_notified: AtomicBool::new(false),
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

#[tauri::command]
pub fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
pub async fn check_for_updates(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<UpdateCheckResult, AppError> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let language = state
        .ai_config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .language;

    let updater = match app.updater() {
        Ok(updater) => updater,
        Err(err) => {
            return Ok(UpdateCheckResult {
                current_version: current.clone(),
                latest_version: None,
                update_available: false,
                message: format_update_check_error(language, &current, &err.to_string()),
            });
        }
    };

    match updater.check().await {
        Ok(Some(update)) => {
            let latest = update
                .version
                .trim()
                .trim_start_matches(['v', 'V'])
                .to_string();
            let message = format_update_available(language, &latest, &current);
            Ok(UpdateCheckResult {
                current_version: current,
                latest_version: Some(latest),
                update_available: true,
                message,
            })
        }
        Ok(None) => Ok(UpdateCheckResult {
            current_version: current.clone(),
            latest_version: Some(current.clone()),
            update_available: false,
            message: format_update_up_to_date(language, &current),
        }),
        Err(err) => Ok(UpdateCheckResult {
            current_version: current.clone(),
            latest_version: None,
            update_available: false,
            message: format_update_check_error(language, &current, &err.to_string()),
        }),
    }
}

#[tauri::command]
pub async fn install_update(
    app: tauri::AppHandle,
    on_event: Channel<UpdateInstallEvent>,
) -> Result<(), AppError> {
    let _ = on_event.send(UpdateInstallEvent::Checking);

    let updater = app
        .updater()
        .map_err(|err| AppError::Update(err.to_string()))?;
    let update = updater
        .check()
        .await
        .map_err(|err| AppError::Update(err.to_string()))?
        .ok_or_else(|| AppError::Update("No update available.".to_string()))?;

    let _ = on_event.send(UpdateInstallEvent::Downloading {
        downloaded_bytes: 0,
        total_bytes: None,
    });

    let mut downloaded_bytes = 0_u64;
    let mut last_reported = 0_u64;
    let channel_dl = on_event.clone();
    let channel_inst = on_event.clone();

    update
        .download_and_install(
            move |chunk_len, total_bytes| {
                downloaded_bytes = downloaded_bytes.saturating_add(chunk_len as u64);
                let reached_end = total_bytes.is_some_and(|total| downloaded_bytes >= total);
                if reached_end || downloaded_bytes.saturating_sub(last_reported) >= 64 * 1024 {
                    last_reported = downloaded_bytes;
                    let _ = channel_dl.send(UpdateInstallEvent::Downloading {
                        downloaded_bytes,
                        total_bytes,
                    });
                }
            },
            move || {
                let _ = channel_inst.send(UpdateInstallEvent::Installing);
            },
        )
        .await
        .map_err(|err| AppError::Update(err.to_string()))?;

    let _ = on_event.send(UpdateInstallEvent::Restarting);
    app.restart()
}

#[tauri::command]
pub fn get_disk_health(app: tauri::AppHandle) -> DiskHealth {
    crate::sync_tray_disk_status(&app);
    read_disk_health()
}

#[tauri::command]
pub async fn reveal_in_finder(path: String, state: State<'_, AppState>) -> Result<(), AppError> {
    let rules = state.current_rules();
    let dev_roots = {
        let cfg = state
            .ai_config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::dev_projects::effective_roots(
            &cfg.dev_project_roots,
            cfg.dev_roots_initialized,
            &rules,
        )
    };
    tauri::async_runtime::spawn_blocking(move || {
        let candidate = Path::new(&path);
        let canonical = validate_cleanable_target(&rules, &path)
            .ok()
            .or_else(|| {
                crate::dev_projects::validate_dev_reveal_target(candidate, &dev_roots, &rules).ok()
            })
            .or_else(|| crate::xcode::validate_xcode_trash_target(candidate, &rules).ok())
            .or_else(|| crate::toolchains::validate_toolchain_cache_target(candidate, &rules).ok())
            .or_else(|| validate_uninstaller_reveal_target(candidate, &rules).ok())
            .ok_or_else(|| {
                AppError::InvalidRevealPath(
                    "Invalid path or outside the allowed scope to reveal in Finder.".to_string(),
                )
            })?;
        let status = Command::new("/usr/bin/open")
            .arg("-R")
            .arg(&canonical)
            .status()
            .map_err(|err| AppError::RevealFailed(err.to_string()))?;
        if !status.success() {
            return Err(AppError::RevealFailed(format!(
                "open exited with status {status}"
            )));
        }
        Ok(())
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))?
}

#[tauri::command]
pub async fn list_apfs_snapshots() -> Result<SnapshotListResult, AppError> {
    tauri::async_runtime::spawn_blocking(list_local_snapshots)
        .await
        .map_err(|err| AppError::TaskJoin(err.to_string()))?
        .map_err(AppError::SnapshotFailed)
}

#[tauri::command]
pub async fn delete_apfs_snapshots(
    date_tokens: Vec<String>,
    app: tauri::AppHandle,
) -> Result<SnapshotDeleteResult, AppError> {
    let result = tauri::async_runtime::spawn_blocking(move || delete_local_snapshots(&date_tokens))
        .await
        .map_err(|err| AppError::TaskJoin(err.to_string()))?
        .map_err(AppError::SnapshotFailed)?;
    if !result.deleted_tokens.is_empty() {
        crate::sync_tray_disk_status(&app);
    }
    Ok(result)
}

#[tauri::command]
pub async fn scan_system(
    min_mb: Option<u64>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    on_event: Channel<ScanEvent>,
) -> Result<ScanSummary, AppError> {
    let _scan_guard =
        ScanGuard::try_acquire(&state.scan_in_progress).ok_or(AppError::ScanInProgress)?;
    state.scan_epoch.fetch_add(1, Ordering::AcqRel);

    let ai_config = state
        .ai_config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let threshold_mb = min_mb.unwrap_or(ai_config.min_mb);
    let language = ai_config.language;
    let ignored_paths: Vec<PathBuf> = ai_config
        .ignored_paths
        .iter()
        .map(|raw| normalize_path(Path::new(raw)))
        .collect();

    let rules = state.current_rules();
    let profile = ai_config.scan_profile;
    let event_channel = on_event.clone();

    let mut raw = tauri::async_runtime::spawn_blocking(move || {
        scan_with_engine_profile(
            &rules,
            &ignored_paths,
            threshold_mb,
            language,
            profile,
            &|event| {
                let _ = event_channel.send(event);
            },
        )
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))?;

    let mut ai_available = false;
    let cache_model = configured_model_key(&ai_config);

    if ai_config.provider != AiProvider::Disabled {
        let cached_hits: Vec<(usize, AiClassification)> = {
            let cache = state
                .ai_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            raw.items
                .iter()
                .enumerate()
                .filter(|(_, item)| item.rule_id.is_none() && !item.is_orphan_app)
                .filter_map(|(idx, item)| {
                    cache
                        .get(AiCacheKey {
                            folder_path: &item.path,
                            language: ai_config.language,
                            provider: ai_config.provider,
                            model: &cache_model,
                            size_bytes: item.size_bytes,
                            file_count: item.file_count,
                        })
                        .map(|hit| (idx, hit))
                })
                .collect()
        };

        if !cached_hits.is_empty() {
            ai_available = true;
            for (idx, classification) in cached_hits {
                apply_classification(&mut raw.items[idx], classification);
            }
        }
    }

    {
        let mut sizes = state
            .last_sizes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sizes.clear();
        for item in &raw.items {
            sizes.insert(item.path.clone(), item.size_bytes);
            for sub in &item.subitems {
                sizes.insert(sub.path.clone(), sub.size_bytes);
            }
        }
    }

    state.scan_epoch.fetch_add(1, Ordering::AcqRel);
    let summary = summarize_raw(raw, ai_available);
    log::info!(
        "Scan finished (profile={:?}, items={}, total_mb={}, dedup_hardlinks={}, skipped_perms={}, duration_ms={})",
        profile,
        summary.item_count,
        summary.total_bytes / (1024 * 1024),
        summary.deduplicated_hardlinks,
        summary.skipped_permission_count,
        summary.duration_ms
    );
    let _ = on_event.send(ScanEvent::Finished {
        summary: summary.clone(),
    });
    crate::sync_tray_disk_status(&app);

    Ok(summary)
}

type PreparedAiEvidence<'a> = (
    String,
    Vec<AiSubfolderEvidence<'a>>,
    Vec<AiExtensionEvidence<'a>>,
);

fn prepare_batch_evidence<'a>(
    targets: &'a [ScanItem],
    home_dir: &Path,
) -> (Vec<String>, Vec<PreparedAiEvidence<'a>>) {
    let keys: Vec<String> = (0..targets.len()).map(|i| i.to_string()).collect();
    let prepared = targets
        .iter()
        .map(|item| {
            let rel = sanitize_relative_path(Path::new(&item.path), home_dir);
            let subs = item
                .subitems
                .iter()
                .map(|sub| AiSubfolderEvidence {
                    name: &sub.name,
                    size_bytes: sub.size_bytes,
                    file_count: sub.file_count,
                    days_since_modified: sub.days_since_modified,
                    known_risk: classify_subpath(&sub.name).map(|(risk, _, _)| risk),
                })
                .collect();
            let exts = item
                .top_extensions
                .iter()
                .map(|ext| AiExtensionEvidence {
                    ext: &ext.ext,
                    size_bytes: ext.size_bytes,
                    file_count: ext.file_count,
                })
                .collect();
            (rel, subs, exts)
        })
        .collect();
    (keys, prepared)
}

fn build_batch_ai_items<'a>(
    targets: &'a [ScanItem],
    keys: &'a [String],
    prepared: &'a [PreparedAiEvidence<'a>],
    language: AppLanguage,
) -> Vec<BatchAiItem<'a>> {
    targets
        .iter()
        .zip(keys.iter())
        .zip(prepared.iter())
        .map(|((item, key), (rel, subs, exts))| BatchAiItem {
            key: key.as_str(),
            input: AiMetadataInput {
                name: &item.name,
                relative_path: rel,
                category: &item.category,
                size_bytes: item.size_bytes,
                file_count: item.file_count,
                days_since_modified: item.days_since_modified,
                language,
                subfolders: subs,
                extensions: exts,
            },
        })
        .collect()
}

#[tauri::command]
pub async fn refine_unknown_items_with_ai(
    items: Vec<ScanItem>,
    state: State<'_, AppState>,
) -> Result<AiRefineResult, AppError> {
    let Some(_refine_guard) = ScanGuard::try_acquire(&state.ai_refine_in_progress) else {
        return Ok(AiRefineResult {
            ai_available: false,
            updated_items: Vec::new(),
            model: None,
        });
    };

    let start_epoch = state.scan_epoch.load(Ordering::Acquire);
    let mut ai_config = state
        .ai_config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();

    if ai_config.provider == AiProvider::Disabled {
        return Ok(AiRefineResult {
            ai_available: false,
            updated_items: Vec::new(),
            model: None,
        });
    }

    let mut targets: Vec<ScanItem> = items
        .into_iter()
        .filter(|item| item.rule_id.is_none() && !item.ai_classified && !item.is_orphan_app)
        .take(MAX_AI_BATCH_ITEMS)
        .collect();

    if targets.is_empty() {
        let ai_status = state.ai_client.check_availability(&ai_config).await;
        return Ok(AiRefineResult {
            ai_available: ai_status.available,
            updated_items: Vec::new(),
            model: ai_status.available.then_some(ai_status.model),
        });
    }

    let ai_status = state.ai_client.check_availability(&ai_config).await;
    if !ai_status.available {
        return Ok(AiRefineResult {
            ai_available: false,
            updated_items: Vec::new(),
            model: None,
        });
    }

    if state.scan_epoch.load(Ordering::Acquire) != start_epoch {
        return Ok(AiRefineResult {
            ai_available: true,
            updated_items: Vec::new(),
            model: Some(ai_status.model),
        });
    }

    if ai_config.provider == AiProvider::Ollama
        && ai_config.ollama_model != "auto"
        && ai_config.ollama_model != ai_status.model
    {
        ai_config.ollama_model = ai_status.model.clone();
        let fresh_snapshot = {
            let mut guard = state
                .ai_config
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.provider == AiProvider::Ollama && guard.ollama_model != "auto" {
                guard.ollama_model = ai_status.model.clone();
                Some(guard.clone())
            } else {
                None
            }
        };
        if let (Some(path), Some(snapshot)) = (state.config_path.as_deref(), fresh_snapshot) {
            let _ = save_persisted_config(path, &snapshot);
        }
    }

    let effective_model = configured_model_key(&ai_config);
    let rules = state.current_rules();
    let home_dir = rules.home_dir();
    let (keys, prepared) = prepare_batch_evidence(&targets, home_dir);
    let batch_items = build_batch_ai_items(&targets, &keys, &prepared, ai_config.language);

    let mut classifications = state
        .ai_client
        .classify_metadata_batch(&ai_config, Some(&ai_status.model), &batch_items)
        .await;

    if state.scan_epoch.load(Ordering::Acquire) != start_epoch {
        return Ok(AiRefineResult {
            ai_available: true,
            updated_items: Vec::new(),
            model: Some(ai_status.model),
        });
    }

    let mut updated_items = Vec::new();
    let mut cache_dirty = false;

    for (idx, mut item) in targets.drain(..).enumerate() {
        if let Some(classification) = classifications.remove(&idx.to_string()) {
            {
                let mut cache = state
                    .ai_cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                cache.insert(
                    AiCacheKey {
                        folder_path: &item.path,
                        language: ai_config.language,
                        provider: ai_config.provider,
                        model: &effective_model,
                        size_bytes: item.size_bytes,
                        file_count: item.file_count,
                    },
                    classification.clone(),
                );
            }
            apply_classification(&mut item, classification);
            updated_items.push(item);
            cache_dirty = true;
        }
    }

    if cache_dirty {
        if let Some(ref cache_path) = state.ai_cache_path {
            let snapshot = state
                .ai_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            let _ = snapshot.save(cache_path);
        }
    }

    if ai_config.provider == AiProvider::Ollama {
        state
            .ai_client
            .unload_ollama_model(&ai_config.ollama_endpoint, &ai_status.model)
            .await;
    }

    Ok(AiRefineResult {
        ai_available: true,
        updated_items,
        model: Some(ai_status.model),
    })
}

fn localize_scan_items_with_state(
    mut items: Vec<ScanItem>,
    language: AppLanguage,
    rules: &RuleEngine,
    ai_config: &AiConfig,
    ai_cache: &AiClassificationCache,
) -> Vec<ScanItem> {
    let cache_model = configured_model_key(ai_config);

    for item in &mut items {
        if item.rule_id.is_some() {
            if let Some(rule) = rules.classify_path(Path::new(&item.path)) {
                item.reason = rule.localized_reason(language).to_string();
            }
        } else if item.is_orphan_app {
            item.reason = orphan_reason(language).to_string();
        } else if !item.ai_classified {
            item.reason = summarize_unknown_subitems(&item.subitems, language);
        }

        for sub in &mut item.subitems {
            if let Some((_, reason, _)) = classify_subpath_localized(&sub.name, language) {
                sub.reason = reason.to_string();
            } else if !item.ai_classified {
                sub.reason = if matches!(sub.risk, RiskLevel::Baixo) {
                    item.reason.clone()
                } else {
                    unknown_subitem_reason(language).to_string()
                };
            }
        }

        if item.ai_classified && ai_config.provider != AiProvider::Disabled {
            if let Some(classification) = ai_cache.get(AiCacheKey {
                folder_path: &item.path,
                language,
                provider: ai_config.provider,
                model: &cache_model,
                size_bytes: item.size_bytes,
                file_count: item.file_count,
            }) {
                apply_classification(item, classification);
            }
        }
    }
    items
}

#[tauri::command]
pub fn localize_scan_items(
    items: Vec<ScanItem>,
    language: AppLanguage,
    state: State<'_, AppState>,
) -> Vec<ScanItem> {
    let ai_config = state
        .ai_config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let ai_cache = state
        .ai_cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let rules = state.current_rules();
    localize_scan_items_with_state(items, language, &rules, &ai_config, &ai_cache)
}

fn invalidate_ai_cache_paths(state: &AppState, removed_paths: &[String]) {
    if removed_paths.is_empty() {
        return;
    }
    let cache_snapshot = {
        let mut cache = state
            .ai_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for removed in removed_paths {
            cache.remove_path(removed);
        }
        cache.clone()
    };
    if let Some(ref cache_path) = state.ai_cache_path {
        let _ = cache_snapshot.save(cache_path);
    }
}

#[tauri::command]
pub async fn trash_items(
    paths: Vec<String>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<TrashResult, AppError> {
    let rules = state.current_rules();
    let known_sizes = state
        .last_sizes
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        move_items_to_trash(&rules, &paths, &known_sizes)
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))?;

    if !result.trashed_paths.is_empty() {
        log::info!(
            "Moved {} item(s) to Trash (freed_mb={}, failed={})",
            result.trashed_paths.len(),
            result.freed_bytes / (1024 * 1024),
            result.failed_paths.len()
        );
        state.scan_epoch.fetch_add(1, Ordering::AcqRel);
        crate::dev_commands::reconcile_removed_paths(
            &state,
            &result.trashed_paths,
            result.freed_bytes,
        );
        invalidate_ai_cache_paths(&state, &result.trashed_paths);
        crate::sync_tray_disk_status(&app);
    }

    Ok(result)
}

#[tauri::command]
pub async fn list_installed_apps(
    state: State<'_, AppState>,
) -> Result<Vec<InstalledAppEntry>, AppError> {
    let rules = state.current_rules();
    let apps = tauri::async_runtime::spawn_blocking(move || run_list_installed_apps(&rules))
        .await
        .map_err(|err| AppError::TaskJoin(err.to_string()))?;
    log::info!("Listed {} user-installed apps for uninstaller", apps.len());
    Ok(apps)
}

#[tauri::command]
pub async fn uninstall_app(
    app_path: String,
    leftover_paths: Vec<String>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<UninstallResult, AppError> {
    let rules = state.current_rules();
    let result = tauri::async_runtime::spawn_blocking(move || {
        run_uninstall_app(&app_path, &leftover_paths, &rules)
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))?;

    if !result.trashed_paths.is_empty() {
        state.scan_epoch.fetch_add(1, Ordering::AcqRel);
        crate::dev_commands::reconcile_removed_paths(
            &state,
            &result.trashed_paths,
            result.freed_bytes,
        );
        invalidate_ai_cache_paths(&state, &result.trashed_paths);
        crate::sync_tray_disk_status(&app);
    }

    log::info!(
        "Uninstaller completed (app_trashed={}, trashed_count={}, freed_mb={}, failed={})",
        result.app_trashed,
        result.trashed_paths.len(),
        result.freed_bytes / (1024 * 1024),
        result.failed.len()
    );
    Ok(result)
}

#[tauri::command]
pub fn get_user_rules_status(state: State<'_, AppState>) -> UserRulesStatus {
    state
        .user_rules_status
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

fn ensure_real_dir(dir: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(AppError::SettingsIo(
                    "Directory path cannot be a symlink or non-directory.".to_string(),
                ));
            }
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(dir).map_err(|e| AppError::SettingsIo(e.to_string()))?;
            let meta =
                fs::symlink_metadata(dir).map_err(|e| AppError::SettingsIo(e.to_string()))?;
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(AppError::SettingsIo(
                    "Directory path cannot be a symlink or non-directory.".to_string(),
                ));
            }
            Ok(())
        }
        Err(err) => Err(AppError::SettingsIo(err.to_string())),
    }
}

fn ensure_user_rules_file(path: &Path) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        ensure_real_dir(parent)?;
    }

    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                return Err(AppError::SettingsIo(
                    "Custom rules path must be a regular non-symlink file.".to_string(),
                ));
            }
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            use std::io::Write;
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
            {
                Ok(mut file) => file
                    .write_all(USER_RULES_TEMPLATE.as_bytes())
                    .map_err(|e| AppError::SettingsIo(e.to_string())),
                Err(create_err) if create_err.kind() == std::io::ErrorKind::AlreadyExists => {
                    let meta = fs::symlink_metadata(path)
                        .map_err(|e| AppError::SettingsIo(e.to_string()))?;
                    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                        return Err(AppError::SettingsIo(
                            "Custom rules path must be a regular non-symlink file.".to_string(),
                        ));
                    }
                    Ok(())
                }
                Err(create_err) => Err(AppError::SettingsIo(create_err.to_string())),
            }
        }
        Err(err) => Err(AppError::SettingsIo(err.to_string())),
    }
}

#[tauri::command]
pub async fn open_user_rules_file(state: State<'_, AppState>) -> Result<UserRulesStatus, AppError> {
    let Some(rules_path) = state.user_rules_path.clone() else {
        return Err(AppError::SettingsIo(
            "Unable to resolve app config directory for user_rules.toml.".to_string(),
        ));
    };

    let path_for_io = rules_path.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), AppError> {
        ensure_user_rules_file(&path_for_io)?;
        let status = Command::new("/usr/bin/open")
            .arg("-R")
            .arg(&path_for_io)
            .status()
            .map_err(|err| AppError::RevealFailed(err.to_string()))?;
        if !status.success() {
            return Err(AppError::RevealFailed(format!(
                "open exited with status {status}"
            )));
        }
        Ok(())
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))??;

    reload_user_rules_inner(&state).await
}

async fn reload_user_rules_inner(state: &AppState) -> Result<UserRulesStatus, AppError> {
    let user_rules_path = state.user_rules_path.clone();
    let (engine, status) = tauri::async_runtime::spawn_blocking(move || {
        RuleEngine::load_with_user_rules(user_rules_path.as_deref())
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))??;

    if let Some(ref err) = status.error {
        let sanitized = sanitize_home_in_message(err, engine.home_dir(), None);
        log::warn!("Reloaded user_rules.toml with parse error: {sanitized}");
    } else {
        log::info!(
            "Reloaded user_rules.toml ({} custom rules)",
            status.custom_rule_count
        );
    }
    {
        let mut rules_guard = state
            .rules
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *rules_guard = Arc::new(engine);
    }
    {
        let mut status_guard = state
            .user_rules_status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *status_guard = status.clone();
    }
    state.scan_epoch.fetch_add(1, Ordering::AcqRel);
    Ok(status)
}

#[tauri::command]
pub async fn reload_user_rules(state: State<'_, AppState>) -> Result<UserRulesStatus, AppError> {
    reload_user_rules_inner(&state).await
}

fn resolve_logs_reveal_target(log_dir: &Path) -> Result<PathBuf, AppError> {
    match fs::symlink_metadata(log_dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(AppError::RevealFailed(
                    "Logs directory cannot be a symlink or non-directory.".to_string(),
                ));
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(log_dir).map_err(|e| AppError::RevealFailed(e.to_string()))?;
            let meta =
                fs::symlink_metadata(log_dir).map_err(|e| AppError::RevealFailed(e.to_string()))?;
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(AppError::RevealFailed(
                    "Logs directory cannot be a symlink or non-directory.".to_string(),
                ));
            }
        }
        Err(err) => return Err(AppError::RevealFailed(err.to_string())),
    }

    let log_file = log_dir.join("macleaner.log");
    let use_log_file = fs::symlink_metadata(&log_file)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.file_type().is_file());
    if use_log_file {
        Ok(log_file)
    } else {
        Ok(log_dir.to_path_buf())
    }
}

#[tauri::command]
pub async fn open_logs_folder(app: tauri::AppHandle) -> Result<(), AppError> {
    let log_dir = app
        .path()
        .app_log_dir()
        .map_err(|err| AppError::RevealFailed(err.to_string()))?;

    tauri::async_runtime::spawn_blocking(move || -> Result<(), AppError> {
        let target = resolve_logs_reveal_target(&log_dir)?;
        let status = Command::new("/usr/bin/open")
            .arg("-R")
            .arg(&target)
            .status()
            .map_err(|err| AppError::RevealFailed(err.to_string()))?;
        if !status.success() {
            return Err(AppError::RevealFailed(format!(
                "open exited with status {status}"
            )));
        }
        Ok(())
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))?
}

#[tauri::command]
pub async fn check_ai_status(state: State<'_, AppState>) -> Result<AiStatus, AppError> {
    let ai_config = state
        .ai_config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    Ok(state.ai_client.check_availability(&ai_config).await)
}

#[tauri::command]
pub async fn list_ollama_models(state: State<'_, AppState>) -> Result<Vec<String>, AppError> {
    let endpoint = state
        .ai_config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .ollama_endpoint
        .clone();
    Ok(state.ai_client.list_ollama_models(&endpoint).await?)
}

#[tauri::command]
pub fn get_ai_config(state: State<'_, AppState>) -> Result<AiConfig, AppError> {
    let config = state
        .ai_config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    Ok(config)
}

fn apply_ai_config_update(
    ai_config: &Mutex<AiConfig>,
    config_path: Option<&Path>,
    mut config: AiConfig,
    scan_epoch: Option<&AtomicU64>,
) -> Result<AiConfig, AppError> {
    config.ignored_paths = normalize_ignored_paths(&config.ignored_paths);
    validate_config(&config)?;
    let mut guard = ai_config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let invalidates_ai = guard.language != config.language || guard.provider != config.provider;
    config.dev_project_roots = guard.dev_project_roots.clone();
    config.dev_roots_initialized = guard.dev_roots_initialized;
    if let Some(path) = config_path {
        save_persisted_config(path, &config)?;
    }
    *guard = config.clone();
    if invalidates_ai {
        if let Some(epoch) = scan_epoch {
            epoch.fetch_add(1, Ordering::AcqRel);
        }
    }
    Ok(config)
}

#[tauri::command]
pub fn set_ai_config(
    config: AiConfig,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<AiConfig, AppError> {
    let updated = apply_ai_config_update(
        &state.ai_config,
        state.config_path.as_deref(),
        config,
        Some(&state.scan_epoch),
    )?;
    crate::sync_tray_disk_status(&app);
    Ok(updated)
}

#[tauri::command]
pub fn add_ignored_path(path: String, state: State<'_, AppState>) -> Result<AiConfig, AppError> {
    let trimmed = path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).is_absolute() {
        return Err(AppError::InvalidRevealPath(
            "Invalid path to ignore.".to_string(),
        ));
    }

    let updated = {
        let mut guard = state
            .ai_config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut next = guard.clone();
        next.ignored_paths.push(trimmed.to_string());
        next.ignored_paths = normalize_ignored_paths(&next.ignored_paths);
        if let Some(ref cfg_path) = state.config_path {
            save_persisted_config(cfg_path, &next)?;
        }
        *guard = next.clone();
        next
    };

    Ok(updated)
}

#[tauri::command]
pub fn remove_ignored_path(path: String, state: State<'_, AppState>) -> Result<AiConfig, AppError> {
    let target = normalize_path(Path::new(path.trim()));
    let updated = {
        let mut guard = state
            .ai_config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut next = guard.clone();
        next.ignored_paths
            .retain(|entry| !paths_equal_platform(Path::new(entry), &target));
        next.ignored_paths = normalize_ignored_paths(&next.ignored_paths);
        if let Some(ref cfg_path) = state.config_path {
            save_persisted_config(cfg_path, &next)?;
        }
        *guard = next.clone();
        next
    };

    Ok(updated)
}

#[tauri::command]
pub fn get_autostart_enabled(app: tauri::AppHandle) -> Result<bool, AppError> {
    app.autolaunch()
        .is_enabled()
        .map_err(|err| AppError::Autostart(err.to_string()))
}

#[tauri::command]
pub fn set_autostart_enabled(enabled: bool, app: tauri::AppHandle) -> Result<bool, AppError> {
    let manager = app.autolaunch();
    if enabled {
        manager
            .enable()
            .map_err(|err| AppError::Autostart(err.to_string()))?;
    } else {
        manager
            .disable()
            .map_err(|err| AppError::Autostart(err.to_string()))?;
    }
    manager
        .is_enabled()
        .map_err(|err| AppError::Autostart(err.to_string()))
}

fn configured_model_key(config: &AiConfig) -> String {
    match config.provider {
        AiProvider::Ollama => config.ollama_model.trim().to_string(),
        AiProvider::ExternalApi => config.external_model.trim().to_string(),
        AiProvider::Disabled => String::new(),
    }
}

fn apply_classification(item: &mut ScanItem, classification: AiClassification) {
    item.risk = classification.risk;
    item.reason = classification.reason;
    item.ai_classified = true;

    for verdict in classification.subfolders {
        if let Some(sub) = item
            .subitems
            .iter_mut()
            .find(|s| s.name.eq_ignore_ascii_case(&verdict.name))
        {
            let locked_high =
                classify_subpath(&sub.name).is_some_and(|(r, _, _)| matches!(r, RiskLevel::Alto));
            if locked_high {
                continue;
            }
            sub.risk = verdict.risk;
            sub.reason = verdict.reason;
            sub.safe_to_clean = verdict.safe_to_clean && matches!(verdict.risk, RiskLevel::Baixo);
        }
    }

    let has_high_sub = item
        .subitems
        .iter()
        .any(|sub| matches!(sub.risk, RiskLevel::Alto));
    if has_high_sub {
        if matches!(item.risk, RiskLevel::Baixo) {
            item.risk = RiskLevel::Alto;
        }
        item.selected = false;
    } else {
        item.selected = matches!(item.risk, RiskLevel::Baixo);
    }

    item.cleanable_bytes = compute_cleanable_bytes(item.risk, item.size_bytes, &item.subitems);
}

fn format_update_check_error(language: AppLanguage, current: &str, detail: &str) -> String {
    match language {
        AppLanguage::PtBr => {
            format!("Não foi possível verificar atualizações (v{current}): {detail}")
        }
        AppLanguage::En => {
            format!("Could not check for updates (v{current}): {detail}")
        }
        AppLanguage::Es => {
            format!("No se pudo comprobar actualizaciones (v{current}): {detail}")
        }
    }
}

fn format_update_available(language: AppLanguage, latest: &str, current: &str) -> String {
    match language {
        AppLanguage::PtBr => format!("Nova versão v{latest} disponível (atual: v{current})."),
        AppLanguage::En => format!("New version v{latest} available (current: v{current})."),
        AppLanguage::Es => format!("Nueva versión v{latest} disponible (actual: v{current})."),
    }
}

fn format_update_up_to_date(language: AppLanguage, current: &str) -> String {
    match language {
        AppLanguage::PtBr => format!("Você já está na versão mais recente (v{current})."),
        AppLanguage::En => format!("You are on the latest version (v{current})."),
        AppLanguage::Es => format!("Ya tienes la versión más reciente (v{current})."),
    }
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
    fs::write(&tmp_path, payload).map_err(|err| AppError::SettingsIo(err.to_string()))?;
    fs::rename(&tmp_path, path).map_err(|err| AppError::SettingsIo(err.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_install_event_serializes_expected_variants() {
        let evt = UpdateInstallEvent::Downloading {
            downloaded_bytes: 512,
            total_bytes: Some(1024),
        };
        let json = serde_json::to_string(&evt).expect("serializes");
        assert!(json.contains("\"event\":\"downloading\""));
        assert!(json.contains("\"downloadedBytes\":512"));
        assert!(json.contains("\"totalBytes\":1024"));
    }

    #[test]
    fn scan_guard_prevents_concurrent_scans_and_releases_on_drop() {
        let flag = Arc::new(AtomicBool::new(false));
        let first = ScanGuard::try_acquire(&flag).expect("first acquires");
        assert!(ScanGuard::try_acquire(&flag).is_none());
        drop(first);
        assert!(ScanGuard::try_acquire(&flag).is_some());
    }

    #[test]
    fn apply_classification_never_selects_parent_with_locked_high_subitem() {
        let mut item = ScanItem {
            id: "unclassified:/Users/tester/Library/Application Support/Steam".to_string(),
            name: "Steam".to_string(),
            path: "/Users/tester/Library/Application Support/Steam".to_string(),
            category: "apps".to_string(),
            size_bytes: 10_000_000,
            file_count: 100,
            days_since_modified: 1,
            risk: RiskLevel::Alto,
            reason: String::new(),
            rule_id: None,
            ai_classified: false,
            is_orphan_app: false,
            selected: false,
            subitems: vec![crate::scanner::ScanSubItem {
                name: "steamapps/common".to_string(),
                path: "/Users/tester/Library/Application Support/Steam/steamapps/common"
                    .to_string(),
                size_bytes: 9_000_000,
                file_count: 80,
                days_since_modified: 1,
                is_dir: true,
                risk: RiskLevel::Alto,
                reason: "Jogos instalados.".to_string(),
                safe_to_clean: false,
            }],
            cleanable_bytes: 0,
            top_extensions: vec![],
        };

        apply_classification(
            &mut item,
            AiClassification {
                risk: RiskLevel::Baixo,
                reason: "Hallucinated safe".to_string(),
                subfolders: vec![crate::ai::AiSubfolderVerdict {
                    name: "steamapps/common".to_string(),
                    risk: RiskLevel::Baixo,
                    reason: "Hallucinated".to_string(),
                    safe_to_clean: true,
                }],
            },
        );

        assert_eq!(item.risk, RiskLevel::Alto);
        assert!(!item.selected);
        assert_eq!(item.subitems[0].risk, RiskLevel::Alto);
        assert!(!item.subitems[0].safe_to_clean);
    }

    #[test]
    fn apply_ai_config_update_unconditionally_preserves_dev_project_roots() {
        let initial = AiConfig {
            dev_project_roots: vec!["/Users/dev/Projects".to_string()],
            dev_roots_initialized: true,
            ..AiConfig::default()
        };
        let lock = Mutex::new(initial);

        let incoming = AiConfig {
            min_mb: 25,
            dev_project_roots: vec!["/stale/clobber".to_string()],
            dev_roots_initialized: true,
            ..AiConfig::default()
        };

        let epoch = AtomicU64::new(0);
        let updated =
            apply_ai_config_update(&lock, None, incoming, Some(&epoch)).expect("update succeeds");
        assert_eq!(updated.min_mb, 25);
        assert_eq!(
            updated.dev_project_roots,
            vec!["/Users/dev/Projects".to_string()]
        );
        assert!(updated.dev_roots_initialized);
        assert_eq!(
            epoch.load(Ordering::Acquire),
            0,
            "min_mb change alone should not bump scan_epoch"
        );

        let lang_change = AiConfig {
            language: AppLanguage::PtBr,
            ..updated.clone()
        };
        let updated = apply_ai_config_update(&lock, None, lang_change, Some(&epoch))
            .expect("language update succeeds");
        assert_eq!(epoch.load(Ordering::Acquire), 1);

        let provider_change = AiConfig {
            provider: AiProvider::Disabled,
            ..updated.clone()
        };
        let updated = apply_ai_config_update(&lock, None, provider_change, Some(&epoch))
            .expect("provider update succeeds");
        assert_eq!(epoch.load(Ordering::Acquire), 2);

        let stored = lock.lock().expect("lock").clone();
        assert_eq!(stored, updated);
    }

    #[test]
    fn batch_prompt_with_opaque_numeric_keys_never_contains_users_path() {
        let home_dir = Path::new("/Users/secretalice");
        let targets = vec![
            ScanItem {
                id: "unclassified:/Users/secretalice/Library/Caches/AlphaApp".to_string(),
                name: "AlphaApp".to_string(),
                path: "/Users/secretalice/Library/Caches/AlphaApp".to_string(),
                category: "caches".to_string(),
                size_bytes: 50_000_000,
                file_count: 120,
                days_since_modified: 4,
                risk: RiskLevel::Alto,
                reason: String::new(),
                rule_id: None,
                ai_classified: false,
                selected: false,
                subitems: vec![],
                cleanable_bytes: 0,
                top_extensions: vec![],
                is_orphan_app: false,
            },
            ScanItem {
                id: "unclassified:/Users/secretalice/Library/Application Support/BetaApp"
                    .to_string(),
                name: "BetaApp".to_string(),
                path: "/Users/secretalice/Library/Application Support/BetaApp".to_string(),
                category: "apps".to_string(),
                size_bytes: 80_000_000,
                file_count: 300,
                days_since_modified: 10,
                risk: RiskLevel::Alto,
                reason: String::new(),
                rule_id: None,
                ai_classified: false,
                selected: false,
                subitems: vec![],
                cleanable_bytes: 0,
                top_extensions: vec![],
                is_orphan_app: false,
            },
        ];

        let (keys, prepared) = prepare_batch_evidence(&targets, home_dir);
        assert_eq!(keys, vec!["0".to_string(), "1".to_string()]);
        let batch_items = build_batch_ai_items(&targets, &keys, &prepared, AppLanguage::En);
        let prompt = crate::ai::build_batch_metadata_prompt(&batch_items, AppLanguage::En);

        assert!(prompt.contains("key=0"));
        assert!(prompt.contains("key=1"));
        assert!(prompt.contains("~/Library/Caches/AlphaApp"));
        assert!(!prompt.contains("/Users/"));
        assert!(!prompt.contains("secretalice"));
    }

    #[test]
    fn localize_scan_items_preserves_subfolders_inherits_low_risk_and_uses_ai_cache() {
        let home_dir = Path::new("/Users/tester");
        let rules = RuleEngine::from_toml_str(include_str!("../rules/known.toml"), home_dir)
            .expect("parse rules");
        let ai_config = AiConfig {
            provider: AiProvider::Ollama,
            ollama_model: "qwen3:8b".to_string(),
            language: AppLanguage::PtBr,
            ..AiConfig::default()
        };
        let mut ai_cache = AiClassificationCache::default();
        ai_cache.insert(
            AiCacheKey {
                folder_path: "/Users/tester/Library/Application Support/CustomAiApp",
                language: AppLanguage::PtBr,
                provider: AiProvider::Ollama,
                model: "qwen3:8b",
                size_bytes: 20_000_000,
                file_count: 40,
            },
            AiClassification {
                risk: RiskLevel::Medio,
                reason: "Artefatos locais em cache do CustomAiApp.".to_string(),
                subfolders: vec![],
            },
        );

        let items = vec![
            ScanItem {
                id: "unclassified:/Users/tester/Library/Application Support/UnknownTool"
                    .to_string(),
                name: "UnknownTool".to_string(),
                path: "/Users/tester/Library/Application Support/UnknownTool".to_string(),
                category: "apps".to_string(),
                size_bytes: 60_000_000,
                file_count: 100,
                days_since_modified: 2,
                risk: RiskLevel::Alto,
                reason: "Top subfolders: data (57 MB).".to_string(),
                rule_id: None,
                ai_classified: false,
                selected: false,
                subitems: vec![crate::scanner::ScanSubItem {
                    name: "data".to_string(),
                    path: "/Users/tester/Library/Application Support/UnknownTool/data".to_string(),
                    size_bytes: 60_000_000,
                    file_count: 100,
                    days_since_modified: 2,
                    is_dir: true,
                    risk: RiskLevel::Alto,
                    reason: "Subfolder without a known rule — review before removing.".to_string(),
                    safe_to_clean: false,
                }],
                cleanable_bytes: 0,
                top_extensions: vec![],
                is_orphan_app: false,
            },
            ScanItem {
                id: "homebrew:/Users/tester/Library/Caches/Homebrew".to_string(),
                name: "Homebrew".to_string(),
                path: "/Users/tester/Library/Caches/Homebrew".to_string(),
                category: "caches".to_string(),
                size_bytes: 30_000_000,
                file_count: 25,
                days_since_modified: 1,
                risk: RiskLevel::Baixo,
                reason: "Downloaded Homebrew packages.".to_string(),
                rule_id: Some("homebrew".to_string()),
                ai_classified: false,
                selected: true,
                subitems: vec![crate::scanner::ScanSubItem {
                    name: "downloads".to_string(),
                    path: "/Users/tester/Library/Caches/Homebrew/downloads".to_string(),
                    size_bytes: 30_000_000,
                    file_count: 25,
                    days_since_modified: 1,
                    is_dir: true,
                    risk: RiskLevel::Baixo,
                    reason: "Downloaded Homebrew packages.".to_string(),
                    safe_to_clean: true,
                }],
                cleanable_bytes: 30_000_000,
                top_extensions: vec![],
                is_orphan_app: false,
            },
            ScanItem {
                id: "unclassified:/Users/tester/Library/Application Support/CustomAiApp"
                    .to_string(),
                name: "CustomAiApp".to_string(),
                path: "/Users/tester/Library/Application Support/CustomAiApp".to_string(),
                category: "apps".to_string(),
                size_bytes: 20_000_000,
                file_count: 40,
                days_since_modified: 5,
                risk: RiskLevel::Medio,
                reason: "Local cache artifacts for CustomAiApp.".to_string(),
                rule_id: None,
                ai_classified: true,
                selected: false,
                subitems: vec![],
                cleanable_bytes: 0,
                top_extensions: vec![],
                is_orphan_app: false,
            },
        ];

        let localized =
            localize_scan_items_with_state(items, AppLanguage::PtBr, &rules, &ai_config, &ai_cache);

        assert!(
            localized[0]
                .reason
                .starts_with("Principais subpastas: data"),
            "unexpected unclassified reason: {}",
            localized[0].reason
        );
        assert_eq!(
            localized[0].subitems[0].reason,
            unknown_subitem_reason(AppLanguage::PtBr)
        );
        assert_eq!(
            localized[1].subitems[0].reason, localized[1].reason,
            "unmatched low-risk subitem must inherit localized parent reason"
        );
        assert_eq!(
            localized[2].reason,
            "Artefatos locais em cache do CustomAiApp."
        );
    }

    #[cfg(unix)]
    #[test]
    fn ensure_user_rules_file_creates_atomically_and_rejects_symlinks_and_dirs() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "macleaner_cmd_rules_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&base).expect("create temp base");

        let rules_file = base.join("cfg/user_rules.toml");
        ensure_user_rules_file(&rules_file).expect("creates template atomically");
        let content = fs::read_to_string(&rules_file).expect("read template");
        assert_eq!(content, USER_RULES_TEMPLATE);

        // Existing regular file must not be overwritten
        fs::write(&rules_file, "# custom\n").expect("overwrite with custom");
        ensure_user_rules_file(&rules_file).expect("accepts existing regular file");
        assert_eq!(
            fs::read_to_string(&rules_file).expect("read custom"),
            "# custom\n"
        );

        // Symlinked file must be rejected
        let secret = base.join("secret.txt");
        fs::write(&secret, "keep").expect("write secret");
        let linked_rules = base.join("cfg/linked_rules.toml");
        std::os::unix::fs::symlink(&secret, &linked_rules).expect("symlink rules");
        assert!(ensure_user_rules_file(&linked_rules).is_err());

        // Directory at rules file path must be rejected
        let dir_as_file = base.join("cfg/dir_rules.toml");
        fs::create_dir_all(&dir_as_file).expect("create dir at file path");
        assert!(ensure_user_rules_file(&dir_as_file).is_err());

        // Symlinked parent directory must be rejected
        let outside_dir = base.join("outside_dir");
        fs::create_dir_all(&outside_dir).expect("create outside dir");
        let linked_parent = base.join("linked_cfg");
        std::os::unix::fs::symlink(&outside_dir, &linked_parent).expect("symlink parent");
        assert!(ensure_user_rules_file(&linked_parent.join("user_rules.toml")).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn resolve_logs_reveal_target_rejects_symlinks_and_falls_back_to_dir() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base =
            std::env::temp_dir().join(format!("macleaner_cmd_logs_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&base).expect("create temp base");

        // Missing log dir is created and returned when macleaner.log does not exist
        let logs_dir = base.join("logs");
        let target = resolve_logs_reveal_target(&logs_dir).expect("creates missing log dir");
        assert_eq!(target, logs_dir);

        // Regular macleaner.log is selected
        let log_file = logs_dir.join("macleaner.log");
        fs::write(&log_file, "info\n").expect("write log file");
        assert_eq!(
            resolve_logs_reveal_target(&logs_dir).expect("selects regular log file"),
            log_file
        );

        // Symlinked macleaner.log falls back to log_dir
        fs::remove_file(&log_file).expect("remove regular log");
        let outside_secret = base.join("secret.log");
        fs::write(&outside_secret, "secret").expect("write secret");
        std::os::unix::fs::symlink(&outside_secret, &log_file).expect("symlink log file");
        assert_eq!(
            resolve_logs_reveal_target(&logs_dir).expect("ignores symlinked log file"),
            logs_dir
        );

        // Symlinked log_dir is rejected
        let linked_logs_dir = base.join("linked_logs");
        std::os::unix::fs::symlink(&logs_dir, &linked_logs_dir).expect("symlink log dir");
        assert!(resolve_logs_reveal_target(&linked_logs_dir).is_err());

        let _ = fs::remove_dir_all(&base);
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
        let state = AppState::new(Some(config_path)).expect("init state");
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

        invalidate_ai_cache_paths(&state, &[target_path.to_string()]);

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
}
