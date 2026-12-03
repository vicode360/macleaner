mod ai;
mod app_icons;
mod cli;
mod commands;
mod containers;
mod dev_commands;
mod dev_projects;
mod disk_health;
mod orphans;
mod rules;
mod scanner;
mod snapshots;
mod toolchains;
mod uninstaller;
mod xcode;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_log::{RotationStrategy, Target, TargetKind};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_positioner::{Position, WindowExt};

use crate::ai::AppLanguage;
use crate::scanner::{read_disk_health, DiskHealth};

pub(crate) const MAIN_WINDOW_LABEL: &str = "main";
const TRAY_ID: &str = "macleaner-tray";
const TRAY_OPEN_MENU_ID: &str = "tray-open";
const TRAY_SCAN_MENU_ID: &str = "tray-scan";
const TRAY_UNINSTALLER_MENU_ID: &str = "tray-uninstaller";
const TRAY_SETTINGS_MENU_ID: &str = "tray-settings";
const QUIT_MENU_ID: &str = "quit";
const FOCUS_HIDE_DEBOUNCE: Duration = Duration::from_millis(200);
const DISK_POLL_INTERVAL: Duration = Duration::from_secs(300);
const LOW_DISK_TRIGGER_PERCENT: u64 = 15;
const LOW_DISK_RESET_PERCENT: u64 = 18;

#[derive(Default)]
pub(crate) struct PopoverState {
    last_hidden: Mutex<Option<Instant>>,
    pub(crate) suppress_hide: AtomicUsize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TrayMenuLabels {
    open: &'static str,
    scan: &'static str,
    uninstaller: &'static str,
    settings: &'static str,
    quit: &'static str,
}

#[must_use]
fn tray_menu_labels(language: AppLanguage) -> TrayMenuLabels {
    match language {
        AppLanguage::En => TrayMenuLabels {
            open: "Open Macleaner",
            scan: "Scan Now",
            uninstaller: "App Uninstaller",
            settings: "Settings",
            quit: "Quit Macleaner",
        },
        AppLanguage::PtBr => TrayMenuLabels {
            open: "Abrir Macleaner",
            scan: "Escanear agora",
            uninstaller: "Desinstalador de Apps",
            settings: "Ajustes",
            quit: "Sair do Macleaner",
        },
        AppLanguage::Es => TrayMenuLabels {
            open: "Abrir Macleaner",
            scan: "Escanear ahora",
            uninstaller: "Desinstalador de Apps",
            settings: "Ajustes",
            quit: "Salir de Macleaner",
        },
    }
}

fn build_tray_menu<M: Manager<tauri::Wry>>(
    manager: &M,
    language: AppLanguage,
) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let labels = tray_menu_labels(language);
    let open_item = MenuItemBuilder::with_id(TRAY_OPEN_MENU_ID, labels.open).build(manager)?;
    let scan_item = MenuItemBuilder::with_id(TRAY_SCAN_MENU_ID, labels.scan).build(manager)?;
    let uninstaller_item =
        MenuItemBuilder::with_id(TRAY_UNINSTALLER_MENU_ID, labels.uninstaller).build(manager)?;
    let settings_item =
        MenuItemBuilder::with_id(TRAY_SETTINGS_MENU_ID, labels.settings).build(manager)?;
    let quit_item = MenuItemBuilder::with_id(QUIT_MENU_ID, labels.quit).build(manager)?;

    MenuBuilder::new(manager)
        .items(&[&open_item, &scan_item, &uninstaller_item, &settings_item])
        .separator()
        .item(&quit_item)
        .build()
}

fn build_appicon_response(png: Option<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    let built = match png {
        Some(bytes) => tauri::http::Response::builder()
            .status(tauri::http::StatusCode::OK)
            .header(tauri::http::header::CONTENT_TYPE, "image/png")
            .header(tauri::http::header::CACHE_CONTROL, "public, max-age=86400")
            .body(bytes),
        None => tauri::http::Response::builder()
            .status(tauri::http::StatusCode::NOT_FOUND)
            .header(tauri::http::header::CONTENT_TYPE, "text/plain")
            .body(b"Not Found".to_vec()),
    };
    built.unwrap_or_else(|_| {
        let mut fallback = tauri::http::Response::new(Vec::new());
        *fallback.status_mut() = tauri::http::StatusCode::INTERNAL_SERVER_ERROR;
        fallback
    })
}

#[must_use]
fn is_below_free_percent(health: &DiskHealth, threshold_percent: u64) -> bool {
    health.total_bytes > 0
        && u128::from(health.finder_available_bytes).saturating_mul(100)
            < u128::from(health.total_bytes).saturating_mul(u128::from(threshold_percent))
}

#[must_use]
fn format_compact_bytes(bytes: u64) -> String {
    const TIB: f64 = 1024.0 * 1024.0 * 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    #[expect(clippy::cast_precision_loss, reason = "display formatting only")]
    let b = bytes as f64;
    if b >= TIB {
        format!("{:.1} TB", b / TIB)
    } else {
        format!("{:.0} GB", (b / GIB).max(0.0))
    }
}

#[must_use]
fn format_tray_title(health: &DiskHealth) -> String {
    if health.total_bytes == 0 {
        return String::new();
    }
    if is_below_free_percent(health, LOW_DISK_TRIGGER_PERCENT) {
        let free_pct = 100_u8.saturating_sub(health.used_percent);
        return format!("⚠ {free_pct}%");
    }
    format_compact_bytes(health.finder_available_bytes)
}

#[must_use]
fn format_tray_tooltip(health: &DiskHealth, language: AppLanguage) -> String {
    if health.total_bytes == 0 {
        return "Macleaner".to_string();
    }
    let free_str = format_compact_bytes(health.finder_available_bytes);
    let total_str = format_compact_bytes(health.total_bytes);
    match language {
        AppLanguage::PtBr => format!(
            "Macleaner — {free_str} livres de {total_str} ({}% em uso)",
            health.used_percent
        ),
        AppLanguage::En => format!(
            "Macleaner — {free_str} free of {total_str} ({}% used)",
            health.used_percent
        ),
        AppLanguage::Es => format!(
            "Macleaner — {free_str} libres de {total_str} ({}% en uso)",
            health.used_percent
        ),
    }
}

fn format_low_disk_notification(health: &DiskHealth, language: AppLanguage) -> (String, String) {
    let free_str = format_compact_bytes(health.finder_available_bytes);
    let free_pct = 100_u8.saturating_sub(health.used_percent);
    match language {
        AppLanguage::PtBr => (
            "Espaço em disco baixo".to_string(),
            format!(
                "{} tem apenas {free_str} ({free_pct}%) livres. Abra o Macleaner para liberar espaço.",
                health.volume_name
            ),
        ),
        AppLanguage::En => (
            "Low disk space".to_string(),
            format!(
                "{} has only {free_str} ({free_pct}%) free. Open Macleaner to reclaim space.",
                health.volume_name
            ),
        ),
        AppLanguage::Es => (
            "Poco espacio en disco".to_string(),
            format!(
                "{} tiene solo {free_str} ({free_pct}%) libres. Abre Macleaner para liberar espacio.",
                health.volume_name
            ),
        ),
    }
}

/// Refreshes the menu bar tray title/tooltip/localized menu, sends a low-disk notification
/// when free space drops below 15%, and returns the freshly read [`DiskHealth`].
pub(crate) fn sync_tray_disk_status(app: &tauri::AppHandle) -> DiskHealth {
    let health = read_disk_health();
    let Some(state) = app.try_state::<commands::AppState>() else {
        return health;
    };
    let (language, alert_enabled) = {
        let cfg = state
            .ai_config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (cfg.language, cfg.low_disk_alert_enabled)
    };

    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let title = format_tray_title(&health);
        let tooltip = format_tray_tooltip(&health, language);
        let _ = tray.set_title(Some(title));
        let _ = tray.set_tooltip(Some(tooltip));

        let mut guard = state
            .last_tray_language
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let latest_language = state
            .ai_config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .language;
        if *guard != Some(latest_language) {
            if let Ok(menu) = build_tray_menu(app, latest_language) {
                if tray.set_menu(Some(menu)).is_ok() {
                    *guard = Some(latest_language);
                }
            }
        }
    }

    if !alert_enabled || health.total_bytes == 0 {
        state.low_disk_notified.store(false, Ordering::Release);
        return health;
    }

    if is_below_free_percent(&health, LOW_DISK_TRIGGER_PERCENT) {
        if state
            .low_disk_notified
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let (title, body) = format_low_disk_notification(&health, language);
            let _ = app.notification().builder().title(title).body(body).show();
        }
    } else if !is_below_free_percent(&health, LOW_DISK_RESET_PERCENT) {
        state.low_disk_notified.store(false, Ordering::Release);
    }

    health
}

fn show_popover(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) else {
        return;
    };
    let _ = window.move_window(Position::TrayCenter);
    let _ = window.show();
    let _ = window.set_focus();
}

fn toggle_popover(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) else {
        return;
    };

    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return;
    }

    if let Some(state) = app.try_state::<PopoverState>() {
        if let Ok(guard) = state.last_hidden.lock() {
            if guard.is_some_and(|hidden_at| hidden_at.elapsed() < FOCUS_HIDE_DEBOUNCE) {
                return;
            }
        }
    }

    show_popover(app);
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let icon = app
        .default_window_icon()
        .ok_or_else(|| tauri::Error::AssetNotFound("default window icon".to_string()))?
        .clone();

    let initial_language = app
        .try_state::<commands::AppState>()
        .map_or(AppLanguage::En, |state| {
            state
                .ai_config
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .language
        });
    let menu = build_tray_menu(app, initial_language)?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            TRAY_OPEN_MENU_ID => show_popover(app),
            TRAY_SCAN_MENU_ID => {
                show_popover(app);
                let _ = app.emit("tray-action", "scan");
            }
            TRAY_UNINSTALLER_MENU_ID => {
                show_popover(app);
                let _ = app.emit("tray-action", "uninstaller");
            }
            TRAY_SETTINGS_MENU_ID => {
                show_popover(app);
                let _ = app.emit("tray-action", "settings");
            }
            QUIT_MENU_ID => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            let app = tray.app_handle();
            tauri_plugin_positioner::on_tray_event(app, &event);

            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_popover(app);
            }
        });

    #[cfg(target_os = "macos")]
    {
        builder = builder.icon_as_template(true);
    }

    builder.build(app)?;
    if let Some(state) = app.try_state::<commands::AppState>() {
        let mut guard = state
            .last_tray_language
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(initial_language);
    }
    Ok(())
}

/// Starts the Tauri application configured as a macOS menu bar popover.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[allow(unused_mut)]
    let mut log_targets = vec![Target::new(TargetKind::LogDir {
        file_name: Some("macleaner".to_string()),
    })];
    #[cfg(debug_assertions)]
    log_targets.push(Target::new(TargetKind::Stdout));

    tauri::Builder::default()
        .manage(PopoverState::default())
        .register_asynchronous_uri_scheme_protocol("appicon", |ctx, request, responder| {
            let icon_id = request.uri().path().trim_start_matches('/').to_string();
            let Some((registry, semaphore)) = ctx
                .app_handle()
                .try_state::<commands::AppState>()
                .map(|state| {
                    (
                        Arc::clone(&state.app_icons),
                        Arc::clone(&state.app_icon_semaphore),
                    )
                })
            else {
                responder.respond(build_appicon_response(None));
                return;
            };
            tauri::async_runtime::spawn(async move {
                let Ok(_permit) = semaphore.acquire_owned().await else {
                    responder.respond(build_appicon_response(None));
                    return;
                };
                let png = tauri::async_runtime::spawn_blocking(move || {
                    registry.resolve_icon_png(&icon_id)
                })
                .await
                .ok()
                .flatten();
                responder.respond(build_appicon_response(png));
            });
        })
        .plugin(
            tauri_plugin_log::Builder::new()
                .targets(log_targets)
                .level(log::LevelFilter::Info)
                .max_file_size(1_000_000)
                .rotation_strategy(RotationStrategy::KeepSome(5))
                .build(),
        )
        .plugin(tauri_plugin_positioner::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            #[cfg(desktop)]
            app.handle()
                .plugin(tauri_plugin_updater::Builder::new().build())?;

            #[cfg(target_os = "macos")]
            {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                    let glass = window_vibrancy::LiquidGlassOptions::new(
                        window_vibrancy::NSGlassEffectViewStyle::Regular,
                    )
                    .radius(24.0)
                    .opaque(false)
                    .interactive(true);

                    if let Err(err) = window_vibrancy::apply_liquid_glass(&window, glass) {
                        log::debug!(
                            "Liquid glass unavailable ({err}), falling back to HudWindow vibrancy"
                        );
                        let _ = window_vibrancy::apply_vibrancy(
                            &window,
                            window_vibrancy::NSVisualEffectMaterial::HudWindow,
                            Some(window_vibrancy::NSVisualEffectState::Active),
                            Some(24.0),
                        );
                    }
                }
            }

            let config_path = app
                .path()
                .app_config_dir()
                .ok()
                .map(|dir| dir.join("settings.json"));
            let cache_dir = app.path().app_cache_dir().ok();
            let app_state = commands::AppState::new(config_path, cache_dir)
                .map_err(|err| Box::new(err) as Box<dyn std::error::Error>)?;
            log::info!("Macleaner v{} initialized", env!("CARGO_PKG_VERSION"));
            app.manage(app_state);

            setup_tray(app)?;
            let _ = sync_tray_disk_status(app.handle());

            let monitor_handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(DISK_POLL_INTERVAL);
                let _ = sync_tray_disk_status(&monitor_handle);
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Focused(false) = event {
                if window.label() == MAIN_WINDOW_LABEL {
                    if let Some(state) = window.try_state::<PopoverState>() {
                        if state.suppress_hide.load(Ordering::Acquire) > 0 {
                            return;
                        }
                        if let Ok(mut guard) = state.last_hidden.lock() {
                            *guard = Some(Instant::now());
                        }
                    }
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_version,
            commands::check_for_updates,
            commands::install_update,
            commands::get_disk_health,
            commands::check_full_disk_access,
            commands::open_full_disk_access_settings,
            commands::reveal_in_finder,
            commands::list_apfs_snapshots,
            commands::delete_apfs_snapshots,
            commands::scan_system,
            commands::refine_unknown_items_with_ai,
            commands::localize_scan_items,
            commands::trash_items,
            commands::list_installed_apps,
            commands::stream_installed_apps,
            commands::uninstall_app,
            commands::get_user_rules_status,
            commands::open_user_rules_file,
            commands::reload_user_rules,
            commands::open_logs_folder,
            commands::check_ai_status,
            commands::list_ollama_models,
            commands::get_ai_config,
            commands::set_ai_config,
            commands::add_ignored_path,
            commands::remove_ignored_path,
            commands::get_autostart_enabled,
            commands::set_autostart_enabled,
            dev_commands::get_dev_project_roots,
            dev_commands::pick_dev_root_folder,
            dev_commands::add_dev_project_root,
            dev_commands::remove_dev_project_root,
            dev_commands::scan_dev_projects,
            dev_commands::trash_dev_project_artifacts,
            dev_commands::inspect_xcode,
            dev_commands::trash_xcode_items,
            dev_commands::delete_unavailable_simulators,
            dev_commands::delete_simulator_runtime,
            dev_commands::inspect_docker_containers,
            dev_commands::prune_docker_scope,
            dev_commands::inspect_dev_toolchains,
            dev_commands::trash_dev_toolchain_cache,
            dev_commands::run_homebrew_clean,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_formatting_and_low_disk_threshold_behave_accurately() {
        let healthy = DiskHealth {
            volume_name: "Macintosh HD".to_string(),
            total_bytes: 500 * 1024 * 1024 * 1024,
            available_bytes: 120 * 1024 * 1024 * 1024,
            used_bytes: 380 * 1024 * 1024 * 1024,
            used_percent: 76,
            purgeable_bytes: 0,
            finder_available_bytes: 120 * 1024 * 1024 * 1024,
        };
        assert!(!is_below_free_percent(&healthy, LOW_DISK_TRIGGER_PERCENT));
        assert_eq!(format_tray_title(&healthy), "120 GB");
        assert!(format_tray_tooltip(&healthy, AppLanguage::En).contains("120 GB free"));

        let low = DiskHealth {
            volume_name: "Macintosh HD".to_string(),
            total_bytes: 500 * 1024 * 1024 * 1024,
            available_bytes: 50 * 1024 * 1024 * 1024,
            used_bytes: 450 * 1024 * 1024 * 1024,
            used_percent: 90,
            purgeable_bytes: 0,
            finder_available_bytes: 50 * 1024 * 1024 * 1024,
        };
        assert!(is_below_free_percent(&low, LOW_DISK_TRIGGER_PERCENT));
        assert_eq!(format_tray_title(&low), "⚠ 10%");
    }

    #[test]
    fn tray_and_notification_align_on_apfs_finder_available_bytes() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let apfs_healthy = DiskHealth {
            volume_name: "Macintosh HD".to_string(),
            total_bytes: 500 * GIB,
            available_bytes: 40 * GIB,
            used_bytes: 360 * GIB,
            used_percent: 72,
            purgeable_bytes: 100 * GIB,
            finder_available_bytes: 140 * GIB,
        };
        assert!(
            !is_below_free_percent(&apfs_healthy, LOW_DISK_TRIGGER_PERCENT),
            "140 GB finder-available of 500 GB (28% free) must not trigger <15% low-disk alert"
        );
        assert_eq!(format_tray_title(&apfs_healthy), "140 GB");
        assert_eq!(
            format_tray_tooltip(&apfs_healthy, AppLanguage::En),
            "Macleaner — 140 GB free of 500 GB (72% used)"
        );

        let apfs_low = DiskHealth {
            volume_name: "Macintosh HD".to_string(),
            total_bytes: 500 * GIB,
            available_bytes: 20 * GIB,
            used_bytes: 450 * GIB,
            used_percent: 90,
            purgeable_bytes: 30 * GIB,
            finder_available_bytes: 50 * GIB,
        };
        assert!(is_below_free_percent(&apfs_low, LOW_DISK_TRIGGER_PERCENT));
        assert_eq!(format_tray_title(&apfs_low), "⚠ 10%");
        let (_, body) = format_low_disk_notification(&apfs_low, AppLanguage::En);
        assert!(
            body.contains("50 GB (10%) free"),
            "notification should reflect finder_available_bytes (50 GB) matching 10% free, got: {body}"
        );
    }

    #[test]
    fn tray_menu_labels_match_supported_languages() {
        let en = tray_menu_labels(AppLanguage::En);
        assert_eq!(en.open, "Open Macleaner");
        assert_eq!(en.scan, "Scan Now");
        assert_eq!(en.uninstaller, "App Uninstaller");
        assert_eq!(en.settings, "Settings");
        assert_eq!(en.quit, "Quit Macleaner");

        let pt = tray_menu_labels(AppLanguage::PtBr);
        assert_eq!(pt.open, "Abrir Macleaner");
        assert_eq!(pt.scan, "Escanear agora");
        assert_eq!(pt.uninstaller, "Desinstalador de Apps");
        assert_eq!(pt.settings, "Ajustes");
        assert_eq!(pt.quit, "Sair do Macleaner");

        let es = tray_menu_labels(AppLanguage::Es);
        assert_eq!(es.open, "Abrir Macleaner");
        assert_eq!(es.scan, "Escanear ahora");
        assert_eq!(es.uninstaller, "Desinstalador de Apps");
        assert_eq!(es.settings, "Ajustes");
        assert_eq!(es.quit, "Salir de Macleaner");
    }

    #[test]
    fn appicon_protocol_response_sets_expected_status_and_headers() {
        let ok_res = build_appicon_response(Some(vec![0x89, b'P', b'N', b'G']));
        assert_eq!(ok_res.status(), tauri::http::StatusCode::OK);
        assert_eq!(
            ok_res
                .headers()
                .get(tauri::http::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("image/png")
        );
        assert_eq!(
            ok_res
                .headers()
                .get(tauri::http::header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("public, max-age=86400")
        );
        assert_eq!(ok_res.body().as_slice(), &[0x89, b'P', b'N', b'G']);

        let miss_res = build_appicon_response(None);
        assert_eq!(miss_res.status(), tauri::http::StatusCode::NOT_FOUND);
        assert_eq!(
            miss_res
                .headers()
                .get(tauri::http::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/plain")
        );
    }
}
