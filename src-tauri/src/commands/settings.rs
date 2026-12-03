//! AI configuration, ignored paths, autostart, user rules, and logs IPC commands.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tauri::{Manager, State};
use tauri_plugin_autostart::ManagerExt;

use crate::ai::{normalize_ignored_paths, validate_config, AiConfig, AiStatus};
use crate::rules::{
    normalize_path, paths_equal_platform, sanitize_home_in_message, RuleEngine, UserRulesStatus,
    USER_RULES_TEMPLATE,
};

use super::{reveal_path_in_finder, save_persisted_config, AppError, AppState};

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
    config_save_lock: Option<&Mutex<()>>,
    config_path: Option<&Path>,
    mut config: AiConfig,
    scan_epoch: Option<&AtomicU64>,
) -> Result<AiConfig, AppError> {
    config.ignored_paths = normalize_ignored_paths(&config.ignored_paths);
    validate_config(&config)?;
    let _io_guard = config_save_lock.map(|lock| {
        lock.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    });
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
        Some(&state.config_save_lock),
        state.config_path.as_deref(),
        config,
        Some(&state.scan_epoch),
    )?;
    tauri::async_runtime::spawn_blocking(move || {
        let _ = crate::sync_tray_disk_status(&app);
    });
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
        let _io_guard = state
            .config_save_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
        let _io_guard = state
            .config_save_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
        reveal_path_in_finder(&path_for_io)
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
        reveal_path_in_finder(&target)
    })
    .await
    .map_err(|err| AppError::TaskJoin(err.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{AiProvider, AppLanguage};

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
        let updated = apply_ai_config_update(&lock, None, None, incoming, Some(&epoch))
            .expect("update succeeds");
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
        let updated = apply_ai_config_update(&lock, None, None, lang_change, Some(&epoch))
            .expect("language update succeeds");
        assert_eq!(epoch.load(Ordering::Acquire), 1);

        let provider_change = AiConfig {
            provider: AiProvider::Disabled,
            ..updated.clone()
        };
        let updated = apply_ai_config_update(&lock, None, None, provider_change, Some(&epoch))
            .expect("provider update succeeds");
        assert_eq!(epoch.load(Ordering::Acquire), 2);

        let stored = lock.lock().expect("lock").clone();
        assert_eq!(stored, updated);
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

        fs::write(&rules_file, "# custom\n").expect("overwrite with custom");
        ensure_user_rules_file(&rules_file).expect("accepts existing regular file");
        assert_eq!(
            fs::read_to_string(&rules_file).expect("read custom"),
            "# custom\n"
        );

        let secret = base.join("secret.txt");
        fs::write(&secret, "keep").expect("write secret");
        let linked_rules = base.join("cfg/linked_rules.toml");
        std::os::unix::fs::symlink(&secret, &linked_rules).expect("symlink rules");
        assert!(ensure_user_rules_file(&linked_rules).is_err());

        let dir_as_file = base.join("cfg/dir_rules.toml");
        fs::create_dir_all(&dir_as_file).expect("create dir at file path");
        assert!(ensure_user_rules_file(&dir_as_file).is_err());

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

        let logs_dir = base.join("logs");
        let target = resolve_logs_reveal_target(&logs_dir).expect("creates missing log dir");
        assert_eq!(target, logs_dir);

        let log_file = logs_dir.join("macleaner.log");
        fs::write(&log_file, "info\n").expect("write log file");
        assert_eq!(
            resolve_logs_reveal_target(&logs_dir).expect("selects regular log file"),
            log_file
        );

        fs::remove_file(&log_file).expect("remove regular log");
        let outside_secret = base.join("secret.log");
        fs::write(&outside_secret, "secret").expect("write secret");
        std::os::unix::fs::symlink(&outside_secret, &log_file).expect("symlink log file");
        assert_eq!(
            resolve_logs_reveal_target(&logs_dir).expect("ignores symlinked log file"),
            logs_dir
        );

        let linked_logs_dir = base.join("linked_logs");
        std::os::unix::fs::symlink(&logs_dir, &linked_logs_dir).expect("symlink log dir");
        assert!(resolve_logs_reveal_target(&linked_logs_dir).is_err());

        let _ = fs::remove_dir_all(&base);
    }
}
