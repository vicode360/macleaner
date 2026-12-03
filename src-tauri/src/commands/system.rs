//! App version, auto-updater, APFS snapshots, and application uninstaller IPC commands.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::State;
use tauri_plugin_updater::UpdaterExt;

use crate::ai::AppLanguage;
use crate::app_icons::AppIconRegistry;
use crate::snapshots::{
    delete_local_snapshots, list_local_snapshots, SnapshotDeleteResult, SnapshotListResult,
};
use crate::uninstaller::{
    list_installed_apps as run_list_installed_apps,
    stream_installed_apps as run_stream_installed_apps, uninstall_app as run_uninstall_app,
    InstalledAppEntry, UninstallResult, UninstallerEvent,
};

use super::{on_paths_trashed, AppError, AppState, AtomicFlagGuard};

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
        let _ = crate::sync_tray_disk_status(&app);
    }
    Ok(result)
}

fn register_app_icons(registry: &AppIconRegistry, apps: &[InstalledAppEntry]) {
    let entries: Vec<(String, PathBuf)> = apps
        .iter()
        .map(|app| (app.icon_id.clone(), PathBuf::from(&app.app_path)))
        .collect();
    registry.register_apps(&entries);
}

#[tauri::command]
pub async fn list_installed_apps(
    state: State<'_, AppState>,
) -> Result<Vec<InstalledAppEntry>, AppError> {
    let _uninstaller_guard = AtomicFlagGuard::try_acquire(&state.uninstaller_scan_in_progress)
        .ok_or(AppError::ScanInProgress)?;
    let rules = state.current_rules();
    let app_icons = Arc::clone(&state.app_icons);
    let apps = tauri::async_runtime::spawn_blocking(move || {
        let apps = run_list_installed_apps(&rules);
        register_app_icons(&app_icons, &apps);
        apps
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))?;
    log::info!("Listed {} user-installed apps for uninstaller", apps.len());
    Ok(apps)
}

#[tauri::command]
pub async fn stream_installed_apps(
    state: State<'_, AppState>,
    on_event: Channel<UninstallerEvent>,
) -> Result<Vec<InstalledAppEntry>, AppError> {
    let _uninstaller_guard = AtomicFlagGuard::try_acquire(&state.uninstaller_scan_in_progress)
        .ok_or(AppError::ScanInProgress)?;
    let rules = state.current_rules();
    let size_cache = Arc::clone(&state.uninstaller_size_cache);
    let app_icons = Arc::clone(&state.app_icons);
    let apps = tauri::async_runtime::spawn_blocking(move || {
        run_stream_installed_apps(&rules, &size_cache, move |event| {
            if let UninstallerEvent::AppsDiscovered { ref apps } = event {
                register_app_icons(&app_icons, apps);
            }
            let _ = on_event.send(event);
        })
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))?;
    log::info!(
        "Streamed {} user-installed apps for uninstaller",
        apps.len()
    );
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
        on_paths_trashed(&app, &state, &result.trashed_paths, result.freed_bytes);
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
}
