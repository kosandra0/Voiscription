//! Floating dictation widget: always-on-top, no taskbar entry and, on Windows, a
//! non-activating tool window (WS_EX_NOACTIVATE) shown with SW_SHOWNOACTIVATE, so showing it
//! never takes focus away from the app the user is typing into.
//!
//! The widget's webview is created lazily, on the first request to show it, to save the memory
//! of a second WebView2 renderer for users who never use it. Every create/show/hide/toggle runs
//! on the main thread through `run_on_main_thread`, so requests are serialized: rapid repeated
//! shortcut presses or concurrent show requests can never build two widget windows.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::events;

pub const LABEL: &str = "widget";

/// Number of widget windows built in this process (diagnostics and tests; expected 0 or 1).
static CREATED: AtomicU32 = AtomicU32::new(0);

/// Whether the widget is on screen, kept here so frequent events need no call to the window thread.
static ON_SCREEN: AtomicBool = AtomicBool::new(false);

pub fn is_on_screen() -> bool {
    ON_SCREEN.load(Ordering::Relaxed)
}

pub fn created_count() -> u32 {
    CREATED.load(Ordering::Relaxed)
}

/// What a request should do once it runs on the main thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Show,
    Hide,
    Toggle,
}

/// What actually happens for a request, given whether the window exists and is visible.
/// Hiding never creates the window; showing creates it if needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    Nothing,
    CreateAndShow,
    Show,
    Hide,
}

pub fn plan(req: Request, exists: bool, visible: bool) -> Plan {
    match (req, exists, visible) {
        (Request::Hide, true, true) => Plan::Hide,
        (Request::Hide, _, _) => Plan::Nothing,
        (Request::Show | Request::Toggle, false, _) => Plan::CreateAndShow,
        (Request::Show, true, _) => Plan::Show,
        (Request::Toggle, true, true) => Plan::Hide,
        (Request::Toggle, true, false) => Plan::Show,
    }
}

/// The window at 100 %. The page zooms its content to the same size (see widget.tsx).
const WIDTH: f64 = 380.0;
const HEIGHT: f64 = 112.0;
/// Without the recognised text.
const COMPACT_WIDTH: f64 = 300.0;
const COMPACT_HEIGHT: f64 = 60.0;

fn size(voice: &crate::storage::settings::VoiceSettings) -> tauri::LogicalSize<f64> {
    let scale = f64::from(voice.widget_size) / 100.0;
    let (w, h) = if voice.widget_compact { (COMPACT_WIDTH, COMPACT_HEIGHT) } else { (WIDTH, HEIGHT) };
    tauri::LogicalSize::new((w * scale).round(), (h * scale).round())
}

/// Applies a new size at once; the middle of the widget stays where it is.
pub fn resize(app: &AppHandle, voice: &crate::storage::settings::VoiceSettings) {
    let app2 = app.clone();
    let wanted = size(voice);
    let _ = app.run_on_main_thread(move || {
        let Some(win) = app2.get_webview_window(LABEL) else { return };
        let (Ok(pos), Ok(old)) = (win.outer_position(), win.outer_size()) else { return };
        let new = wanted.to_physical::<i32>(win.scale_factor().unwrap_or(1.0));
        let (x, y) = (pos.x + (old.width as i32 - new.width) / 2, pos.y + (old.height as i32 - new.height) / 2);
        #[cfg(not(windows))]
        let _ = (x, y);
        #[cfg(windows)]
        if let Ok(hwnd) = win.hwnd() {
            use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
            let flags = SWP_NOACTIVATE | SWP_NOZORDER;
            // SAFETY: our own window handle, on its own thread; the flags avoid activation.
            unsafe { SetWindowPos(hwnd.0 as _, std::ptr::null_mut(), x, y, new.width, new.height, flags) };
        }
    });
}

/// Android has one window per app; the floating bubble there is drawn by Android itself, not by a second webview.
#[cfg(mobile)]
fn build(_app: &AppHandle) -> tauri::Result<WebviewWindow> {
    Err(tauri::Error::WindowNotFound)
}

#[cfg(desktop)]
fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let first = size(&app.state::<crate::state::AppState>().settings().voice);
    let win = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("widget.html".into()))
        .title("Voiscription dictation")
        .inner_size(first.width, first.height)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .build()?;
    CREATED.fetch_add(1, Ordering::Relaxed);
    #[cfg(windows)]
    if let Ok(hwnd) = win.hwnd() {
        make_non_activating(hwnd.0 as isize);
    }
    crate::no_browser_menu(&win);
    position_default(&win);
    tracing::info!("widget window created");
    Ok(win)
}

fn position_default(win: &WebviewWindow) {
    if let Ok(Some(monitor)) = win.primary_monitor() {
        let size = monitor.size();
        let pos = monitor.position();
        let outer = win.outer_size().unwrap_or(tauri::PhysicalSize::new(380, 112));
        let x = pos.x + (size.width as i32 - outer.width as i32) / 2;
        let y = pos.y + size.height as i32 - outer.height as i32 - (size.height as i32 / 12);
        let _ = win.set_position(PhysicalPosition::new(x, y));
    }
}

#[cfg(windows)]
fn make_non_activating(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };
    // SAFETY: hwnd belongs to our own window; we only add extended style bits.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd as _, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd as _, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE as isize) | (WS_EX_TOOLWINDOW as isize));
    }
}

fn show_no_activate(win: &WebviewWindow) {
    ON_SCREEN.store(true, Ordering::Relaxed);
    crate::set_awake(win, true);
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE,
        };
        if let Ok(hwnd) = win.hwnd() {
            // SAFETY: our own window handle; flags explicitly avoid activation.
            unsafe {
                ShowWindow(hwnd.0 as _, SW_SHOWNOACTIVATE);
                SetWindowPos(hwnd.0 as _, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            }
            return;
        }
    }
    let _ = win.show();
}

/// Hides with the same raw API used to show, so tao's (stale) flag cannot turn the hide into a no-op.
fn hide_raw(win: &WebviewWindow) {
    ON_SCREEN.store(false, Ordering::Relaxed);
    crate::set_awake(win, false);
    #[cfg(windows)]
    {
        if let Ok(hwnd) = win.hwnd() {
            // SAFETY: our own window handle.
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
                ShowWindow(hwnd.0 as _, SW_HIDE);
            }
            return;
        }
    }
    let _ = win.hide();
}

/// Real visibility. The window is shown with a raw `ShowWindow(SW_SHOWNOACTIVATE)` so it never takes focus,
/// which bypasses tao's own visibility flag; `WebviewWindow::is_visible()` would then keep reporting `false`
/// and every toggle would turn into "show" (seen in the real app). Ask Windows instead.
fn is_shown(win: &WebviewWindow) -> bool {
    #[cfg(windows)]
    {
        if let Ok(hwnd) = win.hwnd() {
            // SAFETY: read-only query on our own window handle.
            return unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd.0 as _) != 0 };
        }
    }
    win.is_visible().unwrap_or(false)
}

/// Runs on the main thread only.
fn handle(app: &AppHandle, req: Request) {
    if crate::is_quitting() {
        return;
    }
    let existing = app.get_webview_window(LABEL);
    let visible = existing.as_ref().map(is_shown).unwrap_or(false);
    match plan(req, existing.is_some(), visible) {
        Plan::Nothing => {}
        Plan::Hide => {
            if let Some(w) = existing {
                hide_raw(&w);
            }
        }
        Plan::Show => {
            if let Some(w) = existing {
                show_no_activate(&w);
            }
        }
        Plan::CreateAndShow => match build(app) {
            Ok(w) => show_no_activate(&w),
            Err(e) => {
                tracing::warn!("widget window could not be created: {e}");
                events::notice(
                    app,
                    "error",
                    "The floating widget could not be opened. Voice typing still works; you can follow it on the \
                     Voice Typing page.",
                );
            }
        },
    }
}

fn dispatch(app: &AppHandle, req: Request) {
    // Nothing to show on Android (see `build`), and no error notice about it either.
    if cfg!(mobile) {
        return;
    }
    let app2 = app.clone();
    if let Err(e) = app.run_on_main_thread(move || handle(&app2, req)) {
        tracing::warn!("widget request could not be scheduled: {e}");
    }
}

/// Shows the widget without activating it, creating it on first use.
pub fn show(app: &AppHandle) {
    dispatch(app, Request::Show);
}

/// Hides the widget. Never creates it.
pub fn hide(app: &AppHandle) {
    dispatch(app, Request::Hide);
}

/// Shows or hides the widget, creating it on first use.
pub fn toggle(app: &AppHandle) {
    dispatch(app, Request::Toggle);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hide_never_creates_and_show_creates_once() {
        assert_eq!(plan(Request::Hide, false, false), Plan::Nothing);
        assert_eq!(plan(Request::Hide, true, false), Plan::Nothing);
        assert_eq!(plan(Request::Hide, true, true), Plan::Hide);
        assert_eq!(plan(Request::Show, false, false), Plan::CreateAndShow);
        assert_eq!(plan(Request::Show, true, false), Plan::Show);
        assert_eq!(plan(Request::Show, true, true), Plan::Show);
        assert_eq!(plan(Request::Toggle, false, false), Plan::CreateAndShow);
        assert_eq!(plan(Request::Toggle, true, true), Plan::Hide);
        assert_eq!(plan(Request::Toggle, true, false), Plan::Show);
    }

    #[test]
    fn repeated_requests_reuse_one_window() {
        // Requests run one after another on the main thread; simulate that sequence.
        let (mut exists, mut visible, mut built) = (false, false, 0);
        for req in [Request::Toggle, Request::Toggle, Request::Show, Request::Show, Request::Hide, Request::Toggle] {
            match plan(req, exists, visible) {
                Plan::CreateAndShow => {
                    built += 1;
                    exists = true;
                    visible = true;
                }
                Plan::Show => visible = true,
                Plan::Hide => visible = false,
                Plan::Nothing => {}
            }
        }
        assert_eq!(built, 1);
        assert!(visible);
    }
}
