//! Unicode text insertion into the focused application via Windows `SendInput`.
//! Text is never logged. Elevated apps, secure desktops and some custom controls reject
//! simulated input (Windows UIPI); callers fall back to the clipboard when allowed.

use crate::error::{AppError, AppResult};

/// Opaque foreground window handle captured when dictation starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowTarget(pub isize);

#[derive(Debug, PartialEq, Eq)]
pub enum InsertOutcome {
    Inserted,
    /// Focus is in a password field: nothing was typed.
    SkippedPassword,
    /// No usable foreground window.
    NoTarget,
    /// The target lost focus just before typing: nothing was typed.
    FocusChanged,
}

/// Converts text into the UTF-16 units / Enter presses to send. `\r\n` and `\r` become one Enter.
pub fn plan_units(text: &str) -> Vec<Unit> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::with_capacity(normalized.len());
    for ch in normalized.chars() {
        if ch == '\n' {
            out.push(Unit::Enter);
        } else if ch == '\t' {
            out.push(Unit::Char('\t' as u16));
        } else if !ch.is_control() {
            let mut buf = [0u16; 2];
            for u in ch.encode_utf16(&mut buf) {
                out.push(Unit::Char(*u));
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Char(u16),
    Enter,
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
        VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetGUIThreadInfo, GetWindowLongW, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
        ES_PASSWORD, GUITHREADINFO, GWL_STYLE,
    };

    pub fn foreground() -> Option<WindowTarget> {
        // SAFETY: simple Win32 query with no arguments.
        let h = unsafe { GetForegroundWindow() };
        if h.is_null() {
            None
        } else {
            Some(WindowTarget(h as isize))
        }
    }

    pub fn is_valid(t: WindowTarget) -> bool {
        // SAFETY: IsWindow accepts any value and validates it.
        unsafe { IsWindow(t.0 as HWND) != 0 }
    }

    pub fn belongs_to_current_process(t: WindowTarget) -> bool {
        let mut pid = 0u32;
        // SAFETY: valid out pointer; invalid handles simply yield pid 0.
        unsafe { GetWindowThreadProcessId(t.0 as HWND, &mut pid) };
        pid == std::process::id()
    }

    pub fn focus(t: WindowTarget) -> bool {
        // SAFETY: allowed because our process currently owns the foreground (caller checks).
        unsafe { SetForegroundWindow(t.0 as HWND) != 0 }
    }

    /// Detects classic Win32 password edit boxes (ES_PASSWORD). Browser/custom password fields
    /// cannot be detected this way; this is documented as a limitation.
    pub fn focused_is_password(t: WindowTarget) -> bool {
        // SAFETY: GUITHREADINFO is plain data with cbSize set; handles are validated by Win32.
        unsafe {
            let tid = GetWindowThreadProcessId(t.0 as HWND, std::ptr::null_mut());
            let mut info: GUITHREADINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if GetGUIThreadInfo(tid, &mut info) == 0 || info.hwndFocus.is_null() {
                return false;
            }
            let style = GetWindowLongW(info.hwndFocus, GWL_STYLE) as u32;
            style & (ES_PASSWORD as u32) != 0
        }
    }

    /// Waits (up to ~1.5 s) until Ctrl/Shift/Alt/Win are released so typed characters are not
    /// combined with the user's still-held hotkey modifiers.
    pub fn wait_for_modifiers_released() {
        let keys = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN];
        for _ in 0..75 {
            // SAFETY: GetAsyncKeyState is a pure query.
            let held = keys.iter().any(|k| unsafe { GetAsyncKeyState(*k as i32) } as u16 & 0x8000 != 0);
            if !held {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn key_input(vk: u16, scan: u16, flags: u32) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        }
    }

    pub fn send_units(units: &[Unit]) -> AppResult<()> {
        const CHUNK: usize = 64;
        for chunk in units.chunks(CHUNK) {
            let mut inputs = Vec::with_capacity(chunk.len() * 2);
            for u in chunk {
                match *u {
                    Unit::Char(c) => {
                        inputs.push(key_input(0, c, KEYEVENTF_UNICODE));
                        inputs.push(key_input(0, c, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                    }
                    Unit::Enter => {
                        inputs.push(key_input(VK_RETURN, 0, 0));
                        inputs.push(key_input(VK_RETURN, 0, KEYEVENTF_KEYUP));
                    }
                }
            }
            // SAFETY: `inputs` is a valid array of INPUT structures of the stated size.
            let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
            if sent as usize != inputs.len() {
                return Err(AppError::Insertion(
                    "Windows blocked the typed input (the target app may be running as administrator).".into(),
                ));
            }
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use win::{
    belongs_to_current_process, focus, focused_is_password, foreground, is_valid, wait_for_modifiers_released,
};

/// Types `text` into the currently focused control of `target`'s thread.
#[cfg(windows)]
pub fn insert_text(target: Option<WindowTarget>, text: &str) -> AppResult<InsertOutcome> {
    let Some(t) = target.filter(|t| win::is_valid(*t)) else {
        return Ok(InsertOutcome::NoTarget);
    };
    if win::focused_is_password(t) {
        return Ok(InsertOutcome::SkippedPassword);
    }
    win::wait_for_modifiers_released();
    // Final guard: only type if the target really has focus now, so keystrokes can never
    // land in a different window (e.g. a refused focus change, or the user switched apps).
    if win::foreground() != Some(t) {
        return Ok(InsertOutcome::FocusChanged);
    }
    win::send_units(&plan_units(text))?;
    Ok(InsertOutcome::Inserted)
}

#[cfg(not(windows))]
pub fn insert_text(_target: Option<WindowTarget>, _text: &str) -> AppResult<InsertOutcome> {
    Err(AppError::Insertion("text insertion is only implemented on Windows".into()))
}
#[cfg(not(windows))]
pub fn foreground() -> Option<WindowTarget> {
    None
}
#[cfg(not(windows))]
pub fn is_valid(_t: WindowTarget) -> bool {
    false
}
#[cfg(not(windows))]
pub fn belongs_to_current_process(_t: WindowTarget) -> bool {
    false
}
#[cfg(not(windows))]
pub fn focus(_t: WindowTarget) -> bool {
    false
}

/// Adds a separating space between consecutive inserted utterances when needed.
pub fn join_piece(previous_tail: Option<char>, piece: &str) -> String {
    let piece = piece.trim();
    if piece.is_empty() {
        return String::new();
    }
    match previous_tail {
        None => piece.to_string(),
        Some(c) if c.is_whitespace() => piece.to_string(),
        Some(_) => format!(" {piece}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_unicode_and_newlines() {
        let u = plan_units("a\r\nb😀\u{7}");
        assert_eq!(u[0], Unit::Char('a' as u16));
        assert_eq!(u[1], Unit::Enter);
        assert_eq!(u[2], Unit::Char('b' as u16));
        // Emoji is a surrogate pair; the bell control char is dropped.
        assert_eq!(u.len(), 5);
        assert_eq!(plan_units("x\ry").iter().filter(|x| **x == Unit::Enter).count(), 1);
    }

    /// Interactive end-to-end check of SendInput typing into a real app (classic Notepad).
    /// Opens a Notepad window and types into it, so it is opt-in:
    /// `cargo test --lib insertion::tests::types_into_notepad -- --ignored`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn types_into_notepad() {
        use windows_sys::Win32::Foundation::{HWND, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, FindWindowExW, GetClassNameW, GetWindowThreadProcessId, SendMessageW, WM_GETTEXT,
            WM_GETTEXTLENGTH,
        };

        struct Find {
            pid: u32,
            hwnd: HWND,
        }
        unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> i32 {
            let f = &mut *(l as *mut Find);
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            let mut cls = [0u16; 64];
            let n = GetClassNameW(h, cls.as_mut_ptr(), 64);
            if pid == f.pid && String::from_utf16_lossy(&cls[..n as usize]) == "Notepad" {
                f.hwnd = h;
                return 0;
            }
            1
        }

        // Closes the Notepad window even if an assertion fails.
        struct KillOnDrop(std::process::Child);
        impl Drop for KillOnDrop {
            fn drop(&mut self) {
                let _ = self.0.kill();
            }
        }
        let child = KillOnDrop(
            std::process::Command::new("notepad.exe")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("start notepad"),
        );
        let mut find = Find { pid: child.0.id(), hwnd: std::ptr::null_mut() };
        for _ in 0..50 {
            // SAFETY: callback only reads window info and writes into `find`, which outlives the call.
            unsafe { EnumWindows(Some(cb), &mut find as *mut Find as LPARAM) };
            if !find.hwnd.is_null() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(!find.hwnd.is_null(), "classic Notepad window not found (Windows 11 Notepad uses a different control)");
        std::thread::sleep(std::time::Duration::from_millis(600));
        let target = WindowTarget(find.hwnd as isize);
        // A background process may not take the foreground directly; attaching to the current
        // foreground thread's input queue is the documented way to be allowed to.
        {
            use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
            use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
            // SAFETY: plain Win32 calls; threads are detached again right after.
            unsafe {
                let fg_thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
                let me = GetCurrentThreadId();
                AttachThreadInput(me, fg_thread, 1);
                let ok = focus(target);
                AttachThreadInput(me, fg_thread, 0);
                assert!(ok, "could not focus Notepad");
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(300));

        let text = "Hello Voiscrption ✓ naïve café 😀\nsecond line";
        let outcome = insert_text(Some(target), text).expect("insert");
        assert_eq!(outcome, InsertOutcome::Inserted);
        std::thread::sleep(std::time::Duration::from_millis(500));

        let edit_class: Vec<u16> = "Edit\0".encode_utf16().collect();
        // SAFETY: plain Win32 calls on a window owned by the child process; buffer sized from WM_GETTEXTLENGTH.
        let got = unsafe {
            let edit = FindWindowExW(find.hwnd, std::ptr::null_mut(), edit_class.as_ptr(), std::ptr::null());
            assert!(!edit.is_null(), "Notepad edit control not found");
            let len = SendMessageW(edit, WM_GETTEXTLENGTH, 0, 0) as usize;
            let mut buf = vec![0u16; len + 1];
            SendMessageW(edit, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as LPARAM);
            String::from_utf16_lossy(&buf[..len])
        };
        drop(child);
        assert_eq!(got, text.replace('\n', "\r\n"));
    }

    /// The guard never types into a window that does not have focus (sends no input).
    #[cfg(windows)]
    #[test]
    fn refuses_when_target_is_not_foreground() {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
        // SAFETY: GetDesktopWindow has no preconditions.
        let desktop = WindowTarget(unsafe { GetDesktopWindow() } as isize);
        assert!(is_valid(desktop));
        assert_ne!(foreground(), Some(desktop));
        assert_eq!(insert_text(Some(desktop), "must not be typed").unwrap(), InsertOutcome::FocusChanged);
    }

    #[test]
    fn joins_pieces_with_spaces() {
        assert_eq!(join_piece(None, " Hello. "), "Hello.");
        assert_eq!(join_piece(Some('.'), "Next"), " Next");
        assert_eq!(join_piece(Some(' '), "Next"), "Next");
        assert_eq!(join_piece(Some('.'), "   "), "");
    }
}
