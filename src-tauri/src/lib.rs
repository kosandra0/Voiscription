//! Voiscrption: voice typing and AI transcription for Windows.

pub mod audio;
pub mod commands;
pub mod error;
pub mod events;
pub mod hotkeys;
pub mod insertion;
pub mod logging;
pub mod media;
pub mod paths;
pub mod recording;
pub mod security;
pub mod state;
pub mod storage;
pub mod system;
pub mod transcription;
pub mod widget;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WindowEvent};

use crate::media::jobs::JobManager;
use crate::paths::AppPaths;
use crate::state::AppState;
use crate::storage::Db;
use crate::transcription::live::DictationController;

static QUITTING: AtomicBool = AtomicBool::new(false);

/// True once an orderly shutdown has started.
pub fn is_quitting() -> bool {
    QUITTING.load(Ordering::SeqCst)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(hotkeys::handle).build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(hotkeys::HotkeyRegistry::default())
        .setup(|app| {
            let handle = app.handle().clone();
            let paths = AppPaths::resolve(&handle)?;
            logging::init(paths.log_dir.clone());
            tracing::info!("Voiscrption {} starting", env!("CARGO_PKG_VERSION"));
            paths::clean_stale_job_dirs(&paths.temp_jobs_dir);
            let db = Db::open(&paths.db_file)?;
            let settings = storage::settings::load(&db)?;
            let low = commands::core::compute_low_resource(&settings);
            let recordings_dir = settings
                .recording
                .folder
                .clone()
                .filter(|f| !f.trim().is_empty())
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| paths.default_recordings_dir.clone());
            let _ = app.asset_protocol_scope().allow_directory(&recordings_dir, false);
            let shortcuts = settings.voice.shortcuts.clone();
            let ptt = settings.voice.push_to_talk_enabled;
            app.manage(AppState {
                db,
                paths,
                settings: RwLock::new(settings),
                recording: Mutex::new(None),
                monitor: Mutex::new(None),
                dictation: DictationController::default(),
                jobs: JobManager::new(),
                low_resource: AtomicBool::new(low),
                main_hidden: AtomicBool::new(false),
            });
            // Before the UI lists recordings: finish any left as .partial.wav by a crash (header rewrite only).
            recording::recover_interrupted(&handle.state::<AppState>());
            handle.state::<AppState>().jobs.start_worker(handle.clone());
            let results = hotkeys::apply(&handle, &shortcuts, ptt);
            for r in results.iter().filter(|r| !r.ok) {
                tracing::warn!("shortcut {} not registered: {:?}", r.action, r.error);
            }
            // The floating widget is created lazily on first show (see widget.rs).
            build_tray(&handle)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                if QUITTING.load(Ordering::SeqCst) {
                    return;
                }
                let app = window.app_handle();
                let state = app.state::<AppState>();
                let recording = state.recording.lock().map(|r| r.is_some()).unwrap_or(false);
                if state.settings().general.close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                    state.main_hidden.store(true, Ordering::Relaxed);
                } else if recording || state.dictation.is_active() || state.jobs.has_active() {
                    // Ask the user (save / discard) instead of losing an active recording.
                    api.prevent_close();
                    events::emit(app, events::CLOSE_REQUESTED, ());
                } else {
                    api.prevent_close();
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move { shutdown(&app).await });
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::core::get_settings,
            commands::core::save_settings,
            commands::core::register_shortcuts,
            commands::core::suspend_shortcuts,
            commands::core::app_info,
            commands::core::provider_status,
            commands::core::save_api_key,
            commands::core::remove_api_key,
            commands::core::test_provider,
            commands::core::list_input_devices,
            commands::core::start_mic_test,
            commands::core::stop_mic_test,
            commands::core::start_dictation,
            commands::core::stop_dictation,
            commands::core::cancel_dictation,
            commands::core::dictation_active,
            commands::core::dictation_metrics,
            commands::core::dictation_snapshot,
            commands::core::set_widget_visible,
            commands::core::copy_text,
            commands::core::quit_app,
            commands::core::show_main_window,
            commands::library::recording_status,
            commands::library::start_recording,
            commands::library::pause_recording,
            commands::library::stop_recording,
            commands::library::discard_recording,
            commands::library::list_recordings,
            commands::library::rename_recording,
            commands::library::favorite_recording,
            commands::library::delete_recording,
            commands::library::open_recording_external,
            commands::library::transcribe_recording,
            commands::library::ffmpeg_status,
            commands::library::import_files,
            commands::library::list_jobs,
            commands::library::cancel_job,
            commands::library::retry_job,
            commands::library::clear_finished_jobs,
            commands::library::list_transcripts,
            commands::library::get_transcript,
            commands::library::update_transcript_text,
            commands::library::rename_transcript,
            commands::library::favorite_transcript,
            commands::library::set_transcript_folder,
            commands::library::list_folders,
            commands::library::delete_transcript,
            commands::library::clear_history,
            commands::library::library_stats,
            commands::library::select_text_version,
            commands::library::accept_enhanced,
            commands::library::enhance_text,
            commands::library::export_transcript,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Voiscrption");
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Open Voiscrption", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", "Start / stop voice typing", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &toggle, &sep, &quit])?;
    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("Voiscrption")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "toggle" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = transcription::live::toggle(&app, "tray").await {
                        events::notice(&app, "error", e.to_string());
                    }
                });
            }
            "quit" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move { shutdown(&app).await });
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    app.state::<AppState>().main_hidden.store(false, Ordering::Relaxed);
}

/// Orderly exit: an active recording is stopped and SAVED (never silently lost), dictation is
/// cancelled, running jobs are cancelled (their temp files are cleaned on next start).
pub async fn shutdown(app: &AppHandle) {
    if QUITTING.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = transcription::live::cancel(app).await;
    let app2 = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = recording::stop(&app2) {
            tracing::warn!("saving recording on exit failed: {e}");
        }
        app2.state::<AppState>().stop_monitor();
    })
    .await;
    for job in app.state::<AppState>().jobs.list() {
        app.state::<AppState>().jobs.cancel(app, &job.id);
    }
    // Give a running job up to 2 s to see the cancellation and kill its FFmpeg child, so no converter process
    // outlives the app (its temp folder is also cleaned at the next start).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while app.state::<AppState>().jobs.has_active() && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    tracing::info!("Voiscrption exiting");
    app.exit(0);
}
