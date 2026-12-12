//! Whether this PC has an internet connection, as Windows sees it. Nothing is sent for it: Windows knows this anyway.

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use tauri::AppHandle;

use crate::events;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Connection {
    /// Connected, or not known: an unknown state never warns or stops anything.
    Online = 0,
    /// There is a network, but Windows finds no internet behind it. A strict firewall can look like this too.
    NoInternet = 1,
    /// No network at all.
    Disconnected = 2,
}

static NOW: AtomicU8 = AtomicU8::new(Connection::Online as u8);
const EVERY: Duration = Duration::from_secs(3);

/// From Windows' `NL_NETWORK_CONNECTIVITY_LEVEL_HINT`.
fn from_level(level: i32) -> Connection {
    match level {
        1 => Connection::Disconnected,
        2 => Connection::NoInternet,
        _ => Connection::Online,
    }
}

#[cfg(windows)]
fn read() -> Connection {
    /// `NL_NETWORK_CONNECTIVITY_HINT`
    #[repr(C)]
    #[derive(Default)]
    struct Hint {
        level: i32,
        cost: i32,
        flags: [u8; 3],
    }
    // Looked up at run time: older versions of Windows 10 do not have it, and the app must start there too.
    // SAFETY: a system library that is loaded anyway; the signature and the struct are those of netioapi.h.
    unsafe {
        let Ok(lib) = libloading::Library::new("iphlpapi.dll") else { return Connection::Online };
        let Ok(get) = lib.get::<unsafe extern "system" fn(*mut Hint) -> u32>(b"GetNetworkConnectivityHint\0") else {
            return Connection::Online;
        };
        let mut hint = Hint::default();
        if get(&mut hint) != 0 {
            return Connection::Online;
        }
        from_level(hint.level)
    }
}

#[cfg(not(windows))]
fn read() -> Connection {
    Connection::Online
}

/// The state right now.
pub fn now() -> Connection {
    read()
}

pub fn is_online() -> bool {
    NOW.load(Ordering::Relaxed) == Connection::Online as u8
}

/// Tells the windows when the connection is lost and when it is back. A short interruption, such as a change of Wi-Fi,
/// is not worth a message: the new state must be seen twice.
pub fn watch(app: AppHandle) {
    NOW.store(read() as u8, Ordering::Relaxed);
    tauri::async_runtime::spawn(async move {
        let mut before = Connection::Online;
        loop {
            tokio::time::sleep(EVERY).await;
            let state = read();
            if state == before && NOW.swap(state as u8, Ordering::Relaxed) != state as u8 {
                tracing::info!("internet connection: {state:?}");
                events::emit(&app, events::CONNECTION, state == Connection::Online);
            }
            before = state;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_known_missing_connection_counts_as_offline() {
        assert_eq!(from_level(1), Connection::Disconnected);
        assert_eq!(from_level(2), Connection::NoInternet);
        // Unknown, internet, a sign-in page, hidden, and whatever comes later.
        for level in [0, 3, 4, 5, 99, -1] {
            assert_eq!(from_level(level), Connection::Online, "{level}");
        }
        let _ = read();
    }
}
