//! Android has no keyboard shortcuts for the whole system. The same functions exist so that the shared code compiles;
//! they register nothing and report every shortcut as not available.

use serde::Serialize;
use tauri::AppHandle;

use crate::storage::settings::ShortcutSettings;

#[derive(Default)]
pub struct HotkeyRegistry;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutResult {
    pub action: &'static str,
    pub accelerator: String,
    pub ok: bool,
    pub error: Option<String>,
}

pub fn apply(_app: &AppHandle, _s: &ShortcutSettings, _push_to_talk: bool) -> Vec<ShortcutResult> {
    Vec::new()
}

pub fn suspend(_app: &AppHandle) {}

pub fn set_cancel_shortcut(_app: &AppHandle, _on: bool) {}
