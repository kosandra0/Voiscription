//! Android has no tray: the commands stay, so the shared page code keeps working, but there is no icon or menu.

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::error::AppResult;
use crate::state::AppState;

pub const LABEL: &str = "tray";

pub fn build(_app: &AppHandle) -> tauri::Result<()> {
    Ok(())
}

pub fn hide(_app: &AppHandle) {}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayState {
    active: bool,
    widget: bool,
}

#[tauri::command]
pub async fn tray_state(app: AppHandle) -> AppResult<TrayState> {
    Ok(TrayState { active: app.state::<AppState>().dictation.is_active(), widget: false })
}

#[tauri::command]
pub async fn tray_menu_ready(_app: AppHandle, _width: f64, _height: f64) -> AppResult<()> {
    Ok(())
}

#[tauri::command]
pub async fn tray_action(_app: AppHandle, _action: String) -> AppResult<()> {
    Ok(())
}
