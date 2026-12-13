//! The icon beside the clock and its menu. Windows can only draw its own grey menu there, so the menu is a small window
//! of the app with the theme, accent and corners the user chose. It is created on the first right click and kept after
//! that. If it cannot be created, Windows' menu takes its place.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

use crate::error::AppResult;
use crate::state::AppState;
use crate::{events, transcription, widget};

pub const LABEL: &str = "tray";
const ICON: &str = "main-tray";
/// Tells the page that it is about to be shown, so that it reads the current state and theme.
const OPENED: &str = "tray-opened";
/// Pages the menu may open.
const PAGES: &[&str] = &["settings", "guide"];

/// Where the icon was clicked; the menu opens there once its page knows its size.
static CLICKED: Mutex<Option<(i32, i32)>> = Mutex::new(None);

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let mut builder = TrayIconBuilder::with_id(ICON)
        .tooltip("Voiscription")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| act(app, event.id.as_ref()))
        .on_tray_icon_event(|tray, event| {
            let TrayIconEvent::Click { button, button_state: MouseButtonState::Up, position, .. } = event else {
                return;
            };
            match button {
                MouseButton::Left => crate::show_main(tray.app_handle()),
                MouseButton::Right => open(tray.app_handle(), (position.x as i32, position.y as i32)),
                _ => {}
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Runs on the main thread.
fn open(app: &AppHandle, at: (i32, i32)) {
    if crate::is_quitting() {
        return;
    }
    if let Ok(mut clicked) = CLICKED.lock() {
        *clicked = Some(at);
    }
    if let Some(win) = app.get_webview_window(LABEL) {
        crate::set_awake(&win, true);
        events::emit(app, OPENED, ());
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("tray.html".into()))
        .title("Voiscription menu")
        .inner_size(280.0, 320.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .build();
    match built {
        Ok(win) => crate::no_browser_menu(&win),
        Err(e) => {
            tracing::warn!("the tray menu window could not be created: {e}");
            if let Err(e) = windows_menu(app) {
                tracing::warn!("tray menu: {e}");
            }
        }
    }
}

/// Windows' own menu, from the next right click on.
fn windows_menu(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("show", "Open Voiscription")?,
            &item("toggle", "Start / stop voice typing")?,
            &item("widget", "Show / hide the widget")?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", "Quit")?,
        ],
    )?;
    match app.tray_by_id(ICON) {
        Some(tray) => tray.set_menu(Some(menu)),
        None => Ok(()),
    }
}

/// The corner of the menu: at the click, opening to the side where there is room, never over the edge of the screen.
fn place(click: (i32, i32), size: (i32, i32), area: (i32, i32, i32, i32)) -> (i32, i32) {
    let (left, top, right, bottom) = area;
    let one = |click: i32, size: i32, from: i32, to: i32| {
        let at = if click + size > to { click - size } else { click };
        at.min(to - size).max(from)
    };
    (one(click.0, size.0, left, right), one(click.1, size.1, top, bottom))
}

pub fn hide(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
        crate::set_awake(&win, false);
    }
}

fn act(app: &AppHandle, action: &str) {
    match action {
        "show" => crate::show_main(app),
        "widget" => widget::toggle(app),
        "toggle" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                // The program the user was typing in gets the focus back first: the words go there.
                tokio::time::sleep(Duration::from_millis(200)).await;
                if let Err(e) = transcription::live::toggle(&app, "tray").await {
                    events::notice(&app, "error", e.to_string());
                }
            });
        }
        "quit" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { crate::shutdown(&app).await });
        }
        page if PAGES.contains(&page) => {
            crate::show_main(app);
            events::emit(app, events::OPEN_PAGE, page.to_string());
        }
        _ => {}
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayState {
    active: bool,
    widget: bool,
}

#[tauri::command]
pub async fn tray_state(app: AppHandle) -> AppResult<TrayState> {
    let active = app.state::<AppState>().dictation.is_active();
    Ok(TrayState { active, widget: widget::is_on_screen() })
}

/// The page has drawn the menu in this size (in CSS pixels): now it can be placed and shown.
#[tauri::command]
pub async fn tray_menu_ready(app: AppHandle, width: f64, height: f64) -> AppResult<()> {
    let app2 = app.clone();
    app.run_on_main_thread(move || {
        // Only once for each click.
        let Some(click) = CLICKED.lock().ok().and_then(|mut c| c.take()) else { return };
        let Some(win) = app2.get_webview_window(LABEL) else { return };
        let monitor = app2.monitor_from_point(click.0.into(), click.1.into()).ok().flatten();
        let scale = monitor.as_ref().map_or(1.0, |m| m.scale_factor());
        let pixels = |css: f64| (css.clamp(40.0, 900.0) * scale).ceil() as i32;
        let size = (pixels(width), pixels(height));
        let (x, y) = match &monitor {
            Some(m) => {
                let area = m.work_area();
                let (left, top) = (area.position.x, area.position.y);
                let (right, bottom) = (left + area.size.width as i32, top + area.size.height as i32);
                place(click, size, (left, top, right, bottom))
            }
            None => (click.0 - size.0, click.1 - size.1),
        };
        let _ = win.set_size(PhysicalSize::new(size.0 as u32, size.1 as u32));
        let _ = win.set_position(PhysicalPosition::new(x, y));
        let _ = win.show();
        let _ = win.set_focus();
        // It closes when it loses the focus, so it must have it.
        #[cfg(windows)]
        if let Ok(h) = win.hwnd() {
            crate::raise(h.0 as _);
        }
    })?;
    Ok(())
}

/// An entry was chosen, or the menu was closed (an empty action).
#[tauri::command]
pub async fn tray_action(app: AppHandle, action: String) -> AppResult<()> {
    let app2 = app.clone();
    app.run_on_main_thread(move || {
        hide(&app2);
        act(&app2, &action);
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_opens_beside_the_icon_and_stays_on_the_screen() {
        let size = (240, 260);
        // Taskbar below, on the right, above and on the left; then a second screen to the left.
        assert_eq!(place((1800, 1060), size, (0, 0, 1920, 1040)), (1560, 780));
        assert_eq!(place((1890, 900), size, (0, 0, 1860, 1080)), (1620, 640));
        assert_eq!(place((1800, 20), size, (0, 40, 1920, 1080)), (1560, 40));
        assert_eq!(place((30, 900), size, (60, 0, 1920, 1080)), (60, 640));
        assert_eq!(place((-500, 1060), size, (-1280, 0, 0, 1040)), (-500, 780));
    }

    #[test]
    fn it_can_open_only_known_pages() {
        assert!(PAGES.contains(&"guide") && !PAGES.contains(&"show") && !PAGES.contains(&""));
    }
}
