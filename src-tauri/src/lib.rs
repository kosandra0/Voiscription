//! Voiscription: voice typing and AI transcription for Windows and Android.

pub mod audio;
pub mod cloud;
pub mod commands;
pub mod error;
pub mod events;
pub mod frame;
#[cfg(desktop)]
pub mod hotkeys;
#[cfg(mobile)]
#[path = "hotkeys/mobile.rs"]
pub mod hotkeys;
pub mod insertion;
pub mod language;
pub mod logging;
pub mod media;
pub mod network;
pub mod paths;
pub mod phone;

/// The version people see. The Android app counts on its own (1.0.0 is its first release); the Windows app uses the
/// crate version. Keep the Android one equal to `version` in tauri.android.conf.json.
/// Where this copy runs, stored with every transcript it makes: "mobile" on Android, "pc" on Windows.
pub const DEVICE: &str = if cfg!(target_os = "android") { "mobile" } else { "pc" };

pub const APP_VERSION: &str = if cfg!(target_os = "android") { "1.6.0" } else { env!("CARGO_PKG_VERSION") };
pub mod recording;
pub mod romanise;
pub mod security;
pub mod state;
pub mod storage;
pub mod system;
pub mod transcription;
#[cfg(desktop)]
pub mod tray;
#[cfg(mobile)]
#[path = "tray_mobile.rs"]
pub mod tray;
pub mod widget;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if !system::may_start("com.voiscrption.desktop") {
        return;
    }
    let builder = tauri::Builder::default();
    // Shortcuts for the whole system, one running copy and updates from GitHub exist on the desktop only.
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(hotkeys::handle).build())
        .plugin(tauri_plugin_updater::Builder::new().build());
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .manage(hotkeys::HotkeyRegistry::default())
        .setup(|app| {
            let handle = app.handle().clone();
            let paths = AppPaths::resolve(&handle)?;
            logging::init(paths.log_dir.clone());
            tracing::info!("Voiscription {} starting", APP_VERSION);
            paths::clean_stale_job_dirs(&paths.temp_jobs_dir);
            transcription::local::SpeechDir(paths.speech_dir.clone()).clean_tmp();
            let db = Db::open(&paths.db_file)?;
            let settings = storage::settings::load(&db)?;
            if let Err(e) = storage::usage::count_older(&db) {
                tracing::warn!("older transcripts could not be counted: {e}");
            }
            if settings.general.run_as_admin && !system::is_elevated() {
                match system::relaunch_elevated() {
                    Ok(()) => {
                        tracing::info!("handing over to the administrator copy");
                        std::process::exit(0);
                    }
                    // Declined: work normally, without access to administrator windows.
                    Err(e) => tracing::info!("not started as administrator: {e}"),
                }
            }
            let low = commands::core::compute_low_resource(&settings);
            let recordings_dir = settings
                .recording
                .folder
                .clone()
                .filter(|f| !f.trim().is_empty())
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| paths.default_recordings_dir.clone());
            let _ = app.asset_protocol_scope().allow_directory(&recordings_dir, false);
            let own_frame = settings.appearance.title_bar != "system";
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
            app.manage(cloud::service::CloudState::new(&app.config().identifier));
            // Before the UI lists recordings: finish any left as .partial.wav by a crash (header rewrite only).
            recording::recover_interrupted(&handle.state::<AppState>());
            handle.state::<AppState>().jobs.start_worker(handle.clone());
            network::watch(handle.clone());
            cloud::service::start(handle.clone());
            let results = hotkeys::apply(&handle, &shortcuts, ptt);
            for r in results.iter().filter(|r| !r.ok) {
                tracing::warn!("shortcut {} not registered: {:?}", r.action, r.error);
            }
            // Created only now: the page asks for the settings as soon as it is loaded, and the Windows question about
            // administrator rights above can stay open for minutes.
            build_main(&handle, own_frame)?;
            phone::init(&handle);
            // The entry that starts the app with Windows asks for the tray only: the window stays closed until opened.
            if system::started_with_windows() && handle.state::<AppState>().settings().general.start_with_windows {
                if let Some(w) = handle.get_webview_window("main") {
                    let _ = w.hide();
                    handle.state::<AppState>().main_hidden.store(true, Ordering::Relaxed);
                    set_awake(&w, false);
                }
            }
            // Keep the Windows entry in step with the setting (a moved or reinstalled program has a new path).
            if let Err(e) = system::set_autostart(handle.state::<AppState>().settings().general.start_with_windows) {
                tracing::warn!("start with Windows: {e}");
            }
            // The floating widget is created lazily on first show (see widget.rs).
            tray::build(&handle)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(
                event,
                WindowEvent::Resized(_) | WindowEvent::Focused(_) | WindowEvent::ScaleFactorChanged { .. }
            ) {
                frame::clean_corner(window.app_handle());
            }
            if window.label() == tray::LABEL && matches!(event, WindowEvent::Focused(false)) {
                tray::hide(window.app_handle());
            }
            if window.label() != "main" {
                return;
            }
            if let WindowEvent::Resized(_) = event {
                // Minimising is reported as a resize.
                if let Some(w) = window.app_handle().get_webview_window("main") {
                    let hidden = window.is_minimized().unwrap_or(false);
                    if window.state::<AppState>().main_hidden.swap(hidden, Ordering::Relaxed) != hidden {
                        set_awake(&w, !hidden);
                    }
                }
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
                    if let Some(w) = app.get_webview_window("main") {
                        set_awake(&w, false);
                    }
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
            commands::core::restart_as_admin,
            commands::core::suspend_shortcuts,
            commands::core::app_info,
            commands::core::provider_status,
            commands::core::save_api_key,
            commands::core::remove_api_key,
            commands::core::test_provider,
            commands::core::chatgpt_sign_in,
            commands::core::cancel_chatgpt_sign_in,
            commands::core::provider_registry,
            commands::core::open_provider_link,
            commands::core::open_about_link,
            commands::core::test_live_session,
            commands::core::live_diagnostics_report,
            commands::core::local_status,
            commands::core::install_local_model,
            commands::core::cancel_local_install,
            commands::core::remove_local_model,
            commands::core::list_input_devices,
            commands::core::start_mic_test,
            commands::core::stop_mic_test,
            commands::core::preview_noise,
            commands::core::start_dictation,
            commands::core::stop_dictation,
            commands::core::cancel_dictation,
            commands::core::pause_dictation,
            commands::core::dictation_active,
            commands::core::dictation_metrics,
            commands::core::dictation_snapshot,
            commands::core::set_widget_visible,
            tray::tray_state,
            tray::tray_menu_ready,
            tray::tray_action,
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
            commands::library::learn_from_edit,
            commands::library::transcript_audio,
            commands::library::transcribe_again,
            commands::library::transcript_providers,
            commands::library::export_recording,
            commands::library::get_learned,
            commands::library::set_correction,
            commands::library::forget_learned,
            commands::library::clear_learned,
            commands::library::rename_transcript,
            commands::library::favorite_transcript,
            commands::library::set_transcript_folder,
            commands::library::list_folders,
            commands::library::delete_transcript,
            commands::library::clear_history,
            commands::library::usage_summary,
            commands::library::english_letters,
            commands::library::translate_transcript,
            commands::library::delete_translation,
            commands::library::recording_transcripts,
            commands::library::clear_usage,
            commands::library::rename_speaker,
            commands::library::select_text_version,
            commands::library::accept_enhanced,
            commands::library::enhance_text,
            commands::library::export_transcript,
            commands::cloud::cloud_status,
            commands::cloud::cloud_sign_in,
            commands::cloud::cloud_sign_up,
            commands::cloud::cloud_restore,
            commands::cloud::cloud_provider_sign_in,
            commands::cloud::cloud_cancel,
            commands::cloud::cloud_forgot_password,
            commands::cloud::cloud_set_password,
            commands::cloud::cloud_sign_out,
            commands::cloud::cloud_enter_code,
            commands::cloud::cloud_start_two_step,
            commands::cloud::cloud_confirm_two_step,
            commands::cloud::cloud_stop_two_step,
            commands::cloud::cloud_enable_sync,
            commands::cloud::cloud_disable_sync,
            commands::cloud::cloud_sync_now,
            commands::cloud::cloud_connect_provider,
            commands::cloud::cloud_connect_email,
            commands::cloud::cloud_connect_code,
            commands::cloud::cloud_connect_choose,
            commands::cloud::cloud_connect_cancel,
            commands::cloud::cloud_disconnect,
            commands::cloud::cloud_download,
            commands::cloud::cloud_delete_data,
            commands::cloud::cloud_delete_account,
            commands::cloud::update_status,
            commands::cloud::check_update,
            commands::cloud::install_update,
            commands::cloud::remind_update_later,
            commands::cloud::open_update_page,
            phone::phone_status,
            phone::phone_open_setting,
            phone::phone_set_bubble,
            phone::phone_dot_look,
            phone::phone_set_bars,
            phone::phone_set_dot_look,
            phone::phone_set_keep_dot,
            phone::phone_set_dot_copies,
        ])
        .build(tauri::generate_context!())
        .expect("error while running Voiscription")
        .run(|_app, event| {
            // Android: removing Voiscription from Recent apps closes its window. With the dot kept, the app goes on
            // without a window, so the dot keeps typing; the dot's Exit ends everything.
            if let tauri::RunEvent::ExitRequested { api, code: None, .. } = &event {
                if cfg!(mobile) && phone::keep_running() {
                    api.prevent_exit();
                }
            }
        });
}

/// The main window. With its own frame it is transparent, so that the page can round its corners; the page also draws
/// the title bar then.
#[cfg(desktop)]
fn build_main(app: &AppHandle, own_frame: bool) -> tauri::Result<()> {
    let w = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Voiscription")
        .inner_size(1180.0, 760.0)
        .min_inner_size(860.0, 560.0)
        .center()
        .transparent(true)
        .decorations(!own_frame)
        .shadow(!own_frame)
        .on_page_load(|w, _| frame::clean_corner(w.app_handle()))
        .build()?;
    no_browser_menu(&w);
    Ok(())
}

/// On Android the window fills the screen and has no frame.
#[cfg(mobile)]
fn build_main(app: &AppHandle, _own_frame: bool) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into())).build()?;
    Ok(())
}

/// Changes between the title bar of Windows and the app's own.
pub(crate) fn set_frame(app: &AppHandle, own_frame: bool) {
    #[cfg(mobile)]
    let _ = (app, own_frame);
    #[cfg(desktop)]
    if let Some(w) = app.get_webview_window("main") {
        if let Err(e) = w.set_decorations(!own_frame).and_then(|()| w.set_shadow(!own_frame)) {
            tracing::warn!("title bar not changed: {e}");
        }
    }
}

/// Shows the main window in front. Runs on the main thread.
pub(crate) fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        set_awake(&w, true);
        let _ = w.show();
        #[cfg(desktop)]
        let _ = w.unminimize();
        let _ = w.set_focus();
        #[cfg(windows)]
        if let Ok(h) = w.hwnd() {
            raise(h.0 as _);
        }
    }
    // Not there yet while Windows asks about administrator rights at the start.
    if let Some(state) = app.try_state::<AppState>() {
        state.main_hidden.store(false, Ordering::Relaxed);
    }
}

/// Takes away what belongs to a browser and not to an app: the right-click menu (Back, Refresh, Print) and, in the
/// finished app, keys such as Ctrl+R and Ctrl+P. Copy, paste and undo keep working.
pub(crate) fn no_browser_menu(w: &tauri::WebviewWindow) {
    #[cfg(not(windows))]
    let _ = w;
    #[cfg(windows)]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
        use windows_core::Interface;
        let r = w.with_webview(|view| {
            // SAFETY: COM calls on the webview's own controller, on its own (the main) thread.
            let done = unsafe {
                view.controller().CoreWebView2().and_then(|v| v.Settings()).and_then(|s| {
                    s.SetAreDefaultContextMenusEnabled(false)?;
                    s.cast::<ICoreWebView2Settings3>()?.SetAreBrowserAcceleratorKeysEnabled(cfg!(debug_assertions))
                })
            };
            if let Err(e) = done {
                tracing::info!("browser menu not turned off: {e}");
            }
        });
        if let Err(e) = r {
            tracing::info!("browser menu not turned off: {e}");
        }
    }
}

/// Tells WebView2 that a window is hidden: it stops drawing and gives memory back to Windows. Scripts and events keep
/// working, so nothing is missed and the window is up to date when it is shown again.
pub(crate) fn set_awake(w: &tauri::WebviewWindow, awake: bool) {
    #[cfg(windows)]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use windows_core::Interface;
        let r = w.with_webview(move |view| {
            let level = if awake {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            };
            // SAFETY: COM calls on the webview's own controller, on its own (the main) thread.
            let done = unsafe {
                let controller = view.controller();
                controller.SetIsVisible(awake).and_then(|()| {
                    controller.CoreWebView2()?.cast::<ICoreWebView2_19>()?.SetMemoryUsageTargetLevel(level)
                })
            };
            if let Err(e) = done {
                // Only an optimisation; an older WebView2 runtime lacks the memory setting.
                tracing::info!("webview power state not changed: {e}");
            }
        });
        if let Err(e) = r {
            tracing::info!("webview power state not changed: {e}");
        }
    }
    #[cfg(not(windows))]
    let _ = (w, awake);
}

/// `set_focus` is refused when another app has the focus, which is always the case for a click on the non-activating
/// widget: the window then stayed hidden behind other windows. Sharing the input state of the foreground thread
/// allows the change; if even that is refused (an administrator window has focus), the window is at least put on top.
#[cfg(windows)]
fn raise(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsHungAppWindow, SetForegroundWindow,
        SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    };
    // SAFETY: our own window; the threads are detached again at once and a hung window is never attached to.
    unsafe {
        let front = GetForegroundWindow();
        if front == hwnd {
            return;
        }
        if !front.is_null() && IsHungAppWindow(front) == 0 {
            let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, std::ptr::null_mut()));
            if me != other && AttachThreadInput(me, other, 1) != 0 {
                BringWindowToTop(hwnd);
                SetForegroundWindow(hwnd);
                AttachThreadInput(me, other, 0);
            }
        }
        if GetForegroundWindow() != hwnd {
            for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
                SetWindowPos(hwnd, place, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

/// Orderly exit: an active recording is stopped and SAVED (never silently lost), dictation is
/// cancelled, running jobs are cancelled (their temp files are cleaned on next start).
pub async fn shutdown(app: &AppHandle) {
    if QUITTING.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = transcription::live::cancel(app).await;
    transcription::local::cancel_install();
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
    let busy = || {
        let s = app.state::<AppState>();
        // A cancelled dictation is still writing its text to the library.
        s.jobs.has_active() || s.dictation.is_running()
    };
    while busy() && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    tracing::info!("Voiscription exiting");
    app.exit(0);
}
