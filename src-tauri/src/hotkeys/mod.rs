//! Global shortcuts (configurable). Escape-to-cancel is registered only while dictation runs,
//! so it never steals Escape from other apps the rest of the time.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

use crate::storage::settings::ShortcutSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Toggle,
    PushToTalk,
    Widget,
    Cancel,
}

#[derive(Default)]
pub struct HotkeyRegistry {
    map: Mutex<HashMap<u32, Action>>,
    registered: Mutex<Vec<Shortcut>>,
    cancel: Mutex<Option<Shortcut>>,
    ptt_started: AtomicBool,
    ptt_held: AtomicBool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutResult {
    pub action: &'static str,
    pub accelerator: String,
    pub ok: bool,
    pub error: Option<String>,
}

/// Converts UI notation ("Ctrl+Shift+Space") to the plugin's accelerator syntax.
pub fn normalize(accel: &str) -> String {
    accel
        .split('+')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .map(|p| match p.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "Control".to_string(),
            "alt" | "option" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "win" | "super" | "meta" | "cmd" => "Super".to_string(),
            "esc" => "Escape".to_string(),
            _ => p.to_string(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

pub fn parse(accel: &str) -> Result<Shortcut, String> {
    let n = normalize(accel);
    let parts: Vec<&str> = n.split('+').collect();
    let has_modifier = parts.iter().any(|p| matches!(*p, "Control" | "Alt" | "Shift" | "Super"));
    let key = parts.last().copied().unwrap_or("");
    let is_function_key = key.len() >= 2 && key.starts_with('F') && key[1..].chars().all(|c| c.is_ascii_digit());
    if !has_modifier && !is_function_key {
        return Err("Use at least one modifier (Ctrl, Alt, Shift or Win), or a function key.".into());
    }
    Shortcut::from_str(&n).map_err(|_| format!("'{accel}' is not a valid shortcut"))
}

pub fn handle(app: &AppHandle, shortcut: &Shortcut, event: ShortcutEvent) {
    let reg = app.state::<HotkeyRegistry>();
    let action = reg.map.lock().ok().and_then(|m| m.get(&shortcut.id()).copied());
    let Some(action) = action else { return };
    let pressed = event.state() == ShortcutState::Pressed;
    let app = app.clone();
    match (action, pressed) {
        (Action::Toggle, true) => {
            tauri::async_runtime::spawn(async move {
                let _ = crate::transcription::live::toggle(&app, "hotkey").await;
            });
        }
        (Action::PushToTalk, true) => {
            reg.ptt_held.store(true, Ordering::SeqCst);
            // Opening the microphone can take a second or more: not on this (the main) thread, where it would
            // freeze the widget and delay the release event.
            tauri::async_runtime::spawn(async move {
                if app.state::<crate::state::AppState>().dictation.is_active() {
                    return;
                }
                let app2 = app.clone();
                let started = tauri::async_runtime::spawn_blocking(move || {
                    crate::transcription::live::start(&app2, crate::transcription::live::PUSH_TO_TALK).is_ok()
                })
                .await
                .unwrap_or(false);
                if !started {
                    return;
                }
                let reg = app.state::<HotkeyRegistry>();
                reg.ptt_started.store(true, Ordering::SeqCst);
                // Released while starting: nobody else will stop this session.
                if !reg.ptt_held.load(Ordering::SeqCst) && reg.ptt_started.swap(false, Ordering::SeqCst) {
                    let _ = crate::transcription::live::stop(&app).await;
                }
            });
        }
        (Action::PushToTalk, false) => {
            reg.ptt_held.store(false, Ordering::SeqCst);
            if reg.ptt_started.swap(false, Ordering::SeqCst) {
                tauri::async_runtime::spawn(async move {
                    let _ = crate::transcription::live::stop(&app).await;
                });
            }
        }
        (Action::Widget, true) => crate::widget::toggle(&app),
        (Action::Cancel, true) => {
            tauri::async_runtime::spawn(async move {
                let _ = crate::transcription::live::cancel(&app).await;
            });
        }
        _ => {}
    }
}

/// (Re)registers the configured shortcuts. Returns one result per shortcut.
pub fn apply(app: &AppHandle, s: &ShortcutSettings, push_to_talk: bool) -> Vec<ShortcutResult> {
    let reg = app.state::<HotkeyRegistry>();
    let gs = app.global_shortcut();
    if let Ok(mut list) = reg.registered.lock() {
        for sc in list.drain(..) {
            let _ = gs.unregister(sc);
        }
    }
    if let Ok(mut m) = reg.map.lock() {
        m.retain(|_, a| *a == Action::Cancel);
    }
    let mut wanted: Vec<(&'static str, Action, &str)> =
        vec![("toggle", Action::Toggle, &s.toggle), ("widget", Action::Widget, &s.widget)];
    if push_to_talk {
        wanted.insert(1, ("pushToTalk", Action::PushToTalk, &s.push_to_talk));
    }
    let mut results = Vec::new();
    let mut seen: HashMap<u32, &'static str> = HashMap::new();
    for (name, action, accel) in wanted {
        if accel.trim().is_empty() {
            results.push(ShortcutResult { action: name, accelerator: String::new(), ok: true, error: None });
            continue;
        }
        let sc = match parse(accel) {
            Ok(sc) => sc,
            Err(e) => {
                results.push(ShortcutResult {
                    action: name,
                    accelerator: accel.to_string(),
                    ok: false,
                    error: Some(e),
                });
                continue;
            }
        };
        if let Some(other) = seen.get(&sc.id()) {
            results.push(ShortcutResult {
                action: name,
                accelerator: accel.to_string(),
                ok: false,
                error: Some(format!("Already used by the {other} shortcut.")),
            });
            continue;
        }
        match gs.register(sc) {
            Ok(()) => {
                seen.insert(sc.id(), name);
                if let Ok(mut m) = reg.map.lock() {
                    m.insert(sc.id(), action);
                }
                if let Ok(mut l) = reg.registered.lock() {
                    l.push(sc);
                }
                results.push(ShortcutResult { action: name, accelerator: accel.to_string(), ok: true, error: None });
            }
            Err(_) => results.push(ShortcutResult {
                action: name,
                accelerator: accel.to_string(),
                ok: false,
                error: Some("Another application is already using this shortcut. Choose a different one.".into()),
            }),
        }
    }
    results
}

/// Unregisters the configured shortcuts (not the dictation Esc) while the Settings page records a new combination,
/// so pressing the current combination is captured by the recorder instead of starting dictation. Resumed by
/// `apply` (the `register_shortcuts` command or a settings save).
pub fn suspend(app: &AppHandle) {
    let reg = app.state::<HotkeyRegistry>();
    let gs = app.global_shortcut();
    if let Ok(mut list) = reg.registered.lock() {
        for sc in list.drain(..) {
            let _ = gs.unregister(sc);
        }
    }
    if let Ok(mut m) = reg.map.lock() {
        m.retain(|_, a| *a == Action::Cancel);
    };
}

pub fn set_cancel_shortcut(app: &AppHandle, on: bool) {
    let reg = app.state::<HotkeyRegistry>();
    let gs = app.global_shortcut();
    let Ok(mut cur) = reg.cancel.lock() else { return };
    if on && cur.is_none() {
        if let Ok(sc) = Shortcut::from_str("Escape") {
            if gs.register(sc).is_ok() {
                if let Ok(mut m) = reg.map.lock() {
                    m.insert(sc.id(), Action::Cancel);
                }
                *cur = Some(sc);
            }
        }
    } else if !on {
        if let Some(sc) = cur.take() {
            let _ = gs.unregister(sc);
            if let Ok(mut m) = reg.map.lock() {
                m.remove(&sc.id());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_validates() {
        assert_eq!(normalize("Ctrl+Shift+Space"), "Control+Shift+Space");
        assert_eq!(normalize("ctrl + alt + Space"), "Control+Alt+Space");
        assert!(parse("Ctrl+Shift+Space").is_ok());
        assert!(parse("Ctrl+Alt+Space").is_ok());
        assert!(parse("Ctrl+Shift+V").is_ok());
        assert!(parse("F9").is_ok());
        assert!(parse("A").is_err());
        assert!(parse("Ctrl+NotAKey").is_err());
        assert_ne!(parse("Ctrl+Shift+Space").unwrap().id(), parse("Ctrl+Alt+Space").unwrap().id());
        assert_eq!(parse("Ctrl+Shift+Space").unwrap().id(), parse("shift+ctrl+space").unwrap().id());
    }
}
