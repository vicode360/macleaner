//! Scanning, AI refinement, localization, disk health, and trash IPC commands.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::State;

use crate::ai::{
    AiCacheKey, AiClassification, AiClassificationCache, AiConfig, AiExtensionEvidence,
    AiMetadataInput, AiProvider, AiSubfolderEvidence, AppLanguage, BatchAiItem,
};
use crate::rules::{
    classify_subpath, classify_subpath_localized, normalize_path, RiskLevel, RuleEngine,
};
use crate::scanner::{
    compute_cleanable_bytes, move_items_to_trash, orphan_reason, sanitize_relative_path,
    scan_with_engine_profile, summarize_raw, summarize_unknown_subitems, unknown_subitem_reason,
    validate_cleanable_target, DiskHealth, ScanEvent, ScanItem, ScanSummary, TrashResult,
};
use crate::uninstaller::validate_uninstaller_reveal_target;

use super::{
    on_paths_trashed, persist_ai_cache_async, persist_config_async, reveal_path_in_finder,
    AppError, AppState, AtomicFlagGuard,
};

const MAX_AI_BATCH_ITEMS: usize = 8;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiRefineResult {
    pub ai_available: bool,
    pub updated_items: Vec<ScanItem>,
    pub model: Option<String>,
}

#[tauri::command]
pub async fn get_disk_health(app: tauri::AppHandle) -> Result<DiskHealth, AppError> {
    tauri::async_runtime::spawn_blocking(move || crate::sync_tray_disk_status(&app))
        .await
        .map_err(|err| AppError::TaskJoin(err.to_string()))
}

#[tauri::command]
pub async fn check_full_disk_access(state: State<'_, AppState>) -> Result<bool, AppError> {
    let rules = state.current_rules();
    tauri::async_runtime::spawn_blocking(move || {
        crate::disk_health::check_full_disk_access(rules.home_dir())
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))
}

#[tauri::command]
pub async fn open_full_disk_access_settings() -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(crate::disk_health::open_full_disk_access_settings)
        .await
        .map_err(|err| AppError::TaskJoin(err.to_string()))?
        .map_err(AppError::SystemSettings)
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
        reveal_path_in_finder(&canonical)
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))?
}

#[tauri::command]
pub async fn scan_system(
    min_mb: Option<u64>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    on_event: Channel<ScanEvent>,
) -> Result<ScanSummary, AppError> {
    let _scan_guard =
        AtomicFlagGuard::try_acquire(&state.scan_in_progress).ok_or(AppError::ScanInProgress)?;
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
    let _ = crate::sync_tray_disk_status(&app);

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
    let Some(_refine_guard) = AtomicFlagGuard::try_acquire(&state.ai_refine_in_progress) else {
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
        let should_persist = {
            let mut guard = state
                .ai_config
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.provider == AiProvider::Ollama && guard.ollama_model != "auto" {
                guard.ollama_model = ai_status.model.clone();
                true
            } else {
                false
            }
        };
        if should_persist {
            persist_config_async(&state);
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
        persist_ai_cache_async(&state);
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
        on_paths_trashed(&app, &state, &result.trashed_paths, result.freed_bytes);
    }

    Ok(result)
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

#[cfg(test)]
mod tests {
    use super::*;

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
                reason: "Installed games.".to_string(),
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
        let rules = RuleEngine::from_toml_str(include_str!("../../rules/known.toml"), home_dir)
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
}
