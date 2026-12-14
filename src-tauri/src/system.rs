//! Hardware facts used for the automatic low-resource mode.

use serde::Serialize;

use crate::error::{AppError, AppResult};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub total_memory_mb: u64,
    pub available_memory_mb: u64,
    pub logical_cpus: usize,
    /// True when automatic low-resource mode should switch on (RAM at/below ~4 GB or little free memory).
    pub low_resource_recommended: bool,
    /// Voiscription itself runs as administrator.
    pub elevated: bool,
}

pub fn system_info() -> SystemInfo {
    let (total, avail) = memory_mb();
    let logical_cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    SystemInfo {
        total_memory_mb: total,
        available_memory_mb: avail,
        logical_cpus,
        low_resource_recommended: recommend_low_resource(total, avail),
        elevated: is_elevated(),
    }
}

pub fn is_elevated() -> bool {
    #[cfg(windows)]
    return crate::insertion::self_elevated();
    #[cfg(not(windows))]
    false
}

/// Passed to the administrator copy: the process it replaces.
const AFTER_EXIT: &str = "--after-exit";
/// Passed by the entry that "Start with Windows" adds: start in the tray, without opening the window.
pub const AUTOSTART: &str = "--autostart";

pub fn started_with_windows() -> bool {
    std::env::args().any(|a| a == AUTOSTART)
}

#[cfg(windows)]
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(windows)]
const RUN_NAME: &str = "Voiscription";

/// Adds or removes the entry that starts the app when the user signs in to Windows (current user only, no rights needed).
#[cfg(windows)]
pub fn set_autostart(on: bool) -> AppResult<()> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ,
    };
    const NOT_FOUND: u32 = 2;
    let key_name = wide(RUN_KEY);
    let value_name = wide(RUN_NAME);
    let exe = std::env::current_exe().map_err(|e| AppError::Io(e.to_string()))?;
    let command = wide(format!("\"{}\" {AUTOSTART}", exe.display()));
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: NUL-terminated strings that outlive the calls; the key is closed.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, key_name.as_ptr(), 0, KEY_SET_VALUE, &mut key) != 0 {
            return Err(AppError::Io("Windows would not let the app change its start-up entry.".into()));
        }
        let code = if on {
            RegSetValueExW(key, value_name.as_ptr(), 0, REG_SZ, command.as_ptr().cast(), (command.len() * 2) as u32)
        } else {
            match RegDeleteValueW(key, value_name.as_ptr()) {
                NOT_FOUND => 0,
                other => other,
            }
        };
        RegCloseKey(key);
        if code != 0 {
            return Err(AppError::Io("Windows would not let the app change its start-up entry.".into()));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_autostart(_on: bool) -> AppResult<()> {
    Ok(())
}

#[cfg(windows)]
fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

/// Starts this program again as administrator. Windows shows its own question; `Err` when it was declined. The new
/// copy waits until this process has ended.
#[cfg(windows)]
pub fn relaunch_elevated() -> AppResult<()> {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_CANCELLED};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let exe = wide(std::env::current_exe().map_err(|e| AppError::Io(e.to_string()))?);
    let args = wide(if started_with_windows() {
        format!("{AFTER_EXIT} {} {AUTOSTART}", std::process::id())
    } else {
        format!("{AFTER_EXIT} {}", std::process::id())
    });
    let verb = wide("runas");
    // SAFETY: NUL-terminated strings that outlive the call.
    unsafe {
        let r = ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            exe.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        if r as isize > 32 {
            return Ok(());
        }
        Err(if GetLastError() == ERROR_CANCELLED {
            AppError::Validation("Administrator access was not allowed, so nothing changed.".into())
        } else {
            AppError::Io("Windows could not start Voiscription as administrator.".into())
        })
    }
}

#[cfg(not(windows))]
pub fn relaunch_elevated() -> AppResult<()> {
    Err(AppError::Validation("Only available on Windows.".into()))
}

/// Before anything starts: waits for the copy this one replaces, and returns false when Voiscription already runs as
/// administrator and this normal copy could not reach it (two copies must never share the database).
#[cfg(windows)]
pub fn may_start(identifier: &str) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, MessageBoxW, MB_ICONINFORMATION, MB_OK};
    let mut args = std::env::args().skip_while(|a| a != AFTER_EXIT).skip(1);
    // SAFETY: plain Win32 calls with NUL-terminated strings; the process handle is closed.
    unsafe {
        if let Some(pid) = args.next().and_then(|p| p.parse().ok()) {
            let old = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if !old.is_null() {
                WaitForSingleObject(old, 20_000);
                CloseHandle(old);
            }
            return true;
        }
        // The message window of the single-instance plugin.
        let (class, name) = (wide(format!("{identifier}-sic")), wide(format!("{identifier}-siw")));
        let hwnd = FindWindowW(class.as_ptr(), name.as_ptr());
        if hwnd.is_null() || !crate::insertion::blocked_by_elevation(crate::insertion::WindowTarget(hwnd as isize)) {
            return true;
        }
        let text = wide("Voiscription is already running as administrator. Open it from its icon next to the clock.");
        let title = wide("Voiscription");
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION);
        false
    }
}

#[cfg(not(windows))]
pub fn may_start(_identifier: &str) -> bool {
    true
}

/// Opens a page or file through the desktop, so that a browser or player never inherits administrator rights.
/// Returns false when the normal way should be used.
pub fn open_unelevated(what: &str) -> bool {
    if !is_elevated() {
        return false;
    }
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let mut explorer = std::process::Command::new(std::path::PathBuf::from(root).join("explorer.exe"));
    #[cfg(windows)]
    {
        // Always in quotation marks: Explorer splits an address at "," and "=" otherwise.
        use std::os::windows::process::CommandExt;
        if what.contains('"') {
            return false;
        }
        explorer.raw_arg(format!("\"{what}\""));
    }
    #[cfg(not(windows))]
    explorer.arg(what);
    explorer.spawn().is_ok()
}

/// Windows version such as "10.0.19045" (no machine or user names).
pub fn windows_version() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
        use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
        // SAFETY: OSVERSIONINFOW is plain data; dwOSVersionInfoSize must be set before the call.
        unsafe {
            let mut v: OSVERSIONINFOW = std::mem::zeroed();
            v.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
            if RtlGetVersion(&mut v) == 0 {
                return format!("{}.{}.{}", v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber);
            }
        }
    }
    "unknown".into()
}

pub fn recommend_low_resource(total_mb: u64, available_mb: u64) -> bool {
    (total_mb > 0 && total_mb <= 4608) || (available_mb > 0 && available_mb < 1024)
}

#[cfg(windows)]
fn memory_mb() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: MEMORYSTATUSEX is plain data; dwLength must be set before the call.
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status) != 0 {
            (status.ullTotalPhys / (1024 * 1024), status.ullAvailPhys / (1024 * 1024))
        } else {
            (0, 0)
        }
    }
}

#[cfg(not(windows))]
fn memory_mb() -> (u64, u64) {
    (0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_version_is_read() {
        assert!(windows_version().starts_with("10.0."), "{}", windows_version());
    }

    #[test]
    fn low_resource_thresholds() {
        assert!(recommend_low_resource(4096, 2000));
        assert!(!recommend_low_resource(8192, 3000));
        assert!(recommend_low_resource(8192, 700));
        assert!(!recommend_low_resource(0, 0));
    }

    #[test]
    fn reads_memory_on_windows() {
        let info = system_info();
        #[cfg(windows)]
        assert!(info.total_memory_mb > 0);
        assert!(info.logical_cpus >= 1);
    }
}
