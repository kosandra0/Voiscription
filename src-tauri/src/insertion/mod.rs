//! Unicode text insertion into the focused application via Windows `SendInput`.
//! Text is never logged. Elevated apps, secure desktops and some custom controls reject
//! simulated input (Windows UIPI); callers fall back to the clipboard when allowed.

use crate::error::{AppError, AppResult};

/// Opaque foreground window handle captured when dictation starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowTarget(pub isize);

/// Where and when text was typed. While nothing else has happened on the keyboard or mouse since, the cursor is still
/// right behind that text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    window: WindowTarget,
    input_at: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InsertOutcome {
    Inserted(Stamp),
    /// Focus is in a password field: nothing was typed.
    SkippedPassword,
    /// No usable foreground window.
    NoTarget,
    /// The target lost focus just before typing: nothing was typed.
    FocusChanged,
    /// The target runs as administrator. Windows drops input from normal apps without reporting an error.
    Elevated,
    /// Ctrl, Shift, Alt or Win is still held, so typing now would trigger shortcuts. Nothing was typed.
    KeysHeld,
}

/// Where the next piece of text goes.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Destination {
    /// Type into the window that has focus.
    Focused,
    /// Voiscrption has focus: give it back to the window where dictation started, then type there.
    BackToStart,
    /// Keep the text in Voiscrption only.
    KeepHere,
}

/// Which window has focus now, seen from the dictation.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Focus {
    None,
    Voiscrption,
    Start,
    Other,
}

/// `start_usable`: dictation started in another app whose window still exists. With the "current" policy, text goes
/// to whichever app has focus, also when dictation was started from Voiscrption itself.
pub fn destination(start_usable: bool, focus: Focus, policy: &str) -> Destination {
    match focus {
        Focus::Start => Destination::Focused,
        Focus::Other if policy == "current" => Destination::Focused,
        Focus::Voiscrption if start_usable => Destination::BackToStart,
        _ => Destination::KeepHere,
    }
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
    Backspace,
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, HANDLE, HWND};
    use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetLastInputInfo, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, LASTINPUTINFO, VK_BACK, VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongW, GetWindowThreadProcessId, IsWindow,
        SetForegroundWindow, ES_PASSWORD, GUITHREADINFO, GWL_STYLE,
    };

    /// When a key, a mouse button or the mouse was last used, typed text included.
    pub fn last_input() -> u32 {
        let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: valid out pointer with cbSize set.
        unsafe { GetLastInputInfo(&mut info) };
        info.dwTime
    }

    fn process_of(h: HWND) -> u32 {
        let mut pid = 0u32;
        // SAFETY: valid out pointer; an invalid handle yields pid 0.
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        pid
    }

    fn image_path(pid: u32) -> Option<String> {
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: the buffer length is passed along and the process handle is closed again.
        let ok = unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(process);
            ok
        };
        (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }

    /// The program's own name for itself, such as "Google Chrome", from its version information.
    fn description(path: &str) -> Option<String> {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let file = wide(path);
        // SAFETY: every pointer stays inside `data`, which outlives its use; lengths come from Windows.
        unsafe {
            let size = GetFileVersionInfoSizeW(file.as_ptr(), std::ptr::null_mut());
            if size == 0 {
                return None;
            }
            let mut data = vec![0u8; size as usize];
            if GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
                return None;
            }
            let query = |key: &str| -> Option<(*const u16, usize)> {
                let key = wide(key);
                let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
                let ok = VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut at, &mut len);
                (ok != 0 && !at.is_null() && len > 0).then_some((at as *const u16, len as usize))
            };
            let (lang, page) = match query("\\VarFileInfo\\Translation") {
                Some((p, n)) if n >= 4 => (*p, *p.add(1)),
                _ => (0x0409, 0x04b0),
            };
            ["FileDescription", "ProductName"].iter().find_map(|field| {
                let (p, n) = query(&format!("\\StringFileInfo\\{lang:04x}{page:04x}\\{field}"))?;
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                let text = text.trim_matches(['\0', ' ']).to_string();
                (!text.is_empty()).then_some(text)
            })
        }
    }

    unsafe extern "system" fn other_process(h: HWND, found: windows_sys::Win32::Foundation::LPARAM) -> i32 {
        // SAFETY: `found` points to the (frame, app) pair of `app_name` for the duration of the enumeration.
        let found = &mut *(found as *mut (u32, u32));
        let pid = process_of(h);
        if pid != 0 && pid != found.0 {
            found.1 = pid;
            return 0;
        }
        1
    }

    /// The name of the app a window belongs to. Never the window title, which can show private content.
    pub fn app_name(t: WindowTarget) -> Option<String> {
        let pid = process_of(t.0 as HWND);
        let mut path = image_path(pid)?;
        if path.to_lowercase().ends_with("applicationframehost.exe") {
            // Store apps live inside a frame of Windows.
            let mut pair = (pid, 0u32);
            // SAFETY: the callback only writes into `pair`, which outlives the call.
            unsafe { EnumChildWindows(t.0 as HWND, Some(other_process), &mut pair as *mut _ as _) };
            path = image_path(pair.1).unwrap_or(path);
        }
        Some(super::app_label(&path, description(&path).as_deref()))
    }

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

    /// Whether a process runs elevated. `None` when Windows refuses to say for another reason than access rights.
    fn elevated(process: HANDLE) -> Option<bool> {
        // SAFETY: valid out pointers of the stated size; the token handle is closed again.
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
                // A normal process may not read the token of an elevated one.
                return (GetLastError() == ERROR_ACCESS_DENIED).then_some(true);
            }
            let mut info = TOKEN_ELEVATION { TokenIsElevated: 0 };
            let mut len = 0u32;
            let size = std::mem::size_of::<TOKEN_ELEVATION>() as u32;
            let ok = GetTokenInformation(token, TokenElevation, &mut info as *mut _ as *mut _, size, &mut len);
            CloseHandle(token);
            (ok != 0).then_some(info.TokenIsElevated != 0)
        }
    }

    pub fn self_elevated() -> bool {
        // SAFETY: the pseudo handle of this process needs no closing.
        unsafe { elevated(GetCurrentProcess()) == Some(true) }
    }

    /// True when the window belongs to an administrator app and Voiscrption is a normal one. `SendInput` then
    /// reports success although nothing arrives, so this has to be asked first.
    pub fn blocked_by_elevation(t: WindowTarget) -> bool {
        // SAFETY: plain queries; the process handle is closed again.
        unsafe {
            if elevated(GetCurrentProcess()) == Some(true) {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(t.0 as HWND, &mut pid);
            if pid == 0 {
                return false;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return GetLastError() == ERROR_ACCESS_DENIED;
            }
            let r = elevated(process);
            CloseHandle(process);
            r == Some(true)
        }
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
    /// combined with the user's still-held hotkey modifiers. Returns whether they are.
    pub fn wait_for_modifiers_released() -> bool {
        let keys = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN];
        for _ in 0..75 {
            // SAFETY: GetAsyncKeyState is a pure query.
            let held = keys.iter().any(|k| unsafe { GetAsyncKeyState(*k as i32) } as u16 & 0x8000 != 0);
            if !held {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        false
    }

    fn key_input(vk: u16, scan: u16, flags: u32) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        }
    }

    /// Whether the app is a game client that drops characters sent quickly (Roblox chat took only some of them).
    pub fn needs_slow_typing(t: WindowTarget) -> bool {
        app_name(t).is_some_and(|n| n.to_lowercase().contains("roblox"))
    }

    pub fn send_units(units: &[Unit], slow: bool) -> AppResult<()> {
        // A few characters at a time, with time between them, for apps that drop what comes too fast.
        // Roblox reads the keyboard once per frame, so a key that goes down and up inside one frame can be lost: in slow
        // mode every key is held for about a frame (18 ms) before it is released.
        let (chunk_len, pause) = if slow { (1, 14) } else { (64, 4) };
        for chunk in units.chunks(chunk_len) {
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
                    Unit::Backspace => {
                        inputs.push(key_input(VK_BACK, 0, 0));
                        inputs.push(key_input(VK_BACK, 0, KEYEVENTF_KEYUP));
                    }
                }
            }
            // One call for the whole batch, or in slow mode one call for the press and one for the release.
            let parts: Vec<&[INPUT]> = if slow { inputs.chunks(1).collect() } else { vec![&inputs[..]] };
            for (n, part) in parts.iter().enumerate() {
                // SAFETY: `part` is a valid array of INPUT structures of the stated size.
                let sent = unsafe { SendInput(part.len() as u32, part.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
                if sent as usize != part.len() {
                    return Err(AppError::Insertion(
                        "Windows blocked the typed input (the target app may be running as administrator).".into(),
                    ));
                }
                if slow && n + 1 < parts.len() {
                    std::thread::sleep(std::time::Duration::from_millis(18));
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(pause));
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use win::{
    app_name, belongs_to_current_process, blocked_by_elevation, focus, focused_is_password, foreground, is_valid,
    self_elevated, wait_for_modifiers_released,
};

/// Types `text` into the currently focused control of `target`'s thread.
///
/// `goes_on`: the text continues the sentence typed at that moment, whose full stop has to go first. One character is
/// deleted only if it is certainly that full stop: same window, and no key or mouse was used since it was typed.
/// Otherwise nothing is deleted and the text starts a new sentence.
#[cfg(windows)]
pub fn insert_text(target: Option<WindowTarget>, text: &str, goes_on: Option<Goes>) -> AppResult<InsertOutcome> {
    let Some(t) = target.filter(|t| win::is_valid(*t)) else {
        return Ok(InsertOutcome::NoTarget);
    };
    if win::focused_is_password(t) {
        return Ok(InsertOutcome::SkippedPassword);
    }
    if win::blocked_by_elevation(t) {
        return Ok(InsertOutcome::Elevated);
    }
    if !win::wait_for_modifiers_released() {
        return Ok(InsertOutcome::KeysHeld);
    }
    // Final guard: only type if the target really has focus now, so keystrokes can never
    // land in a different window (e.g. a refused focus change, or the user switched apps).
    if win::foreground() != Some(t) {
        return Ok(InsertOutcome::FocusChanged);
    }
    let units = match goes_on {
        Some(Goes::After(s)) if s.window == t && s.input_at == win::last_input() => {
            let mut units = vec![Unit::Backspace];
            units.extend(plan_units(text));
            units
        }
        Some(_) => plan_units(&capitalised(text)),
        None => plan_units(text),
    };
    win::send_units(&units, win::needs_slow_typing(t))?;
    // Windows notes the time of the last input a moment after it was sent.
    std::thread::sleep(std::time::Duration::from_millis(15));
    Ok(InsertOutcome::Inserted(Stamp { window: t, input_at: win::last_input() }))
}

#[cfg(not(any(windows, target_os = "android")))]
pub fn insert_text(_target: Option<WindowTarget>, _text: &str, _goes_on: Option<Goes>) -> AppResult<InsertOutcome> {
    Err(AppError::Insertion("text insertion is only implemented on Windows".into()))
}

/// Android: the text goes into the text box of another app through the Voiscription voice keyboard.
/// A target is the package of that app; the ids stand for packages in the order they were first seen.
#[cfg(target_os = "android")]
mod droid {
    use std::sync::Mutex;

    use super::*;

    const OWN: &str = "com.voiscrption.app";
    static PACKAGES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn id(package: String) -> WindowTarget {
        let Ok(mut list) = PACKAGES.lock() else { return WindowTarget(0) };
        let at = list.iter().position(|p| *p == package).unwrap_or_else(|| {
            list.push(package);
            list.len() - 1
        });
        WindowTarget(at as isize + 1)
    }

    pub fn package(t: WindowTarget) -> Option<String> {
        PACKAGES.lock().ok()?.get(usize::try_from(t.0).ok()?.checked_sub(1)?).cloned()
    }

    pub fn foreground() -> Option<WindowTarget> {
        crate::phone::imp::focused_app().map(id)
    }

    pub fn belongs_to_current_process(t: WindowTarget) -> bool {
        package(t).is_some_and(|p| p == OWN)
    }

    pub fn insert_text(target: Option<WindowTarget>, text: &str, goes_on: Option<Goes>) -> AppResult<InsertOutcome> {
        let Some((t, pkg)) = target.and_then(|t| package(t).map(|p| (t, p))) else {
            return Ok(InsertOutcome::NoTarget);
        };
        if pkg == OWN {
            return Ok(InsertOutcome::NoTarget);
        }
        // Continuing the last sentence: Android checks that the character before the cursor is a full stop.
        let (text, drop_stop) = match goes_on {
            Some(Goes::After(s)) if s.window == t => (text.to_string(), true),
            Some(_) => (capitalised(text), false),
            None => (text.to_string(), false),
        };
        match crate::phone::imp::insert(&pkg, &text, drop_stop)? {
            0 => Ok(InsertOutcome::Inserted(Stamp { window: t, input_at: 0 })),
            2 => Ok(InsertOutcome::SkippedPassword),
            3 => Ok(InsertOutcome::FocusChanged),
            _ => Ok(InsertOutcome::NoTarget),
        }
    }
}

#[cfg(target_os = "android")]
pub use droid::{belongs_to_current_process, foreground, insert_text};

#[cfg(target_os = "android")]
pub fn app_name(t: WindowTarget) -> Option<String> {
    droid::package(t)
}

#[cfg(target_os = "android")]
pub fn is_valid(t: WindowTarget) -> bool {
    droid::package(t).is_some()
}
#[cfg(not(windows))]
pub fn blocked_by_elevation(_t: WindowTarget) -> bool {
    false
}

#[cfg(not(any(windows, target_os = "android")))]
pub fn app_name(_t: WindowTarget) -> Option<String> {
    None
}
#[cfg(not(any(windows, target_os = "android")))]
pub fn foreground() -> Option<WindowTarget> {
    None
}
#[cfg(not(any(windows, target_os = "android")))]
pub fn is_valid(_t: WindowTarget) -> bool {
    false
}
#[cfg(not(any(windows, target_os = "android")))]
pub fn belongs_to_current_process(_t: WindowTarget) -> bool {
    false
}
#[cfg(not(windows))]
pub fn focus(_t: WindowTarget) -> bool {
    false
}

/// How a text continues the sentence before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goes {
    /// Its full stop was typed at this moment.
    After(Stamp),
    /// It is not known where that sentence ended up.
    Unknown,
}

/// "Google Chrome" from its version information, or a readable form of the file name ("GTA5", "Half life").
pub fn app_label(path: &str, description: Option<&str>) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file);
    let text = description.map(str::trim).filter(|d| {
        // Some programs leave the field at the name of their build tool or file.
        d.chars().any(char::is_alphanumeric) && !d.to_lowercase().ends_with(".exe")
    });
    let name = match stem.to_lowercase().as_str() {
        // Their descriptions are long or name the engine.
        "explorer" => "Windows Explorer".to_string(),
        "whatsapp" | "whatsapp.root" => "WhatsApp".to_string(),
        "windowsterminal" => "Windows Terminal".to_string(),
        _ => text.map(String::from).unwrap_or_else(|| capitalised(&stem.replace(['_', '-'], " "))),
    };
    name.chars().filter(|c| !c.is_control()).take(60).collect()
}

/// The first letter as a capital.
pub fn capitalised(text: &str) -> String {
    let Some((at, first)) = text.char_indices().find(|(_, c)| c.is_alphanumeric()) else { return text.to_string() };
    format!("{}{}{}", &text[..at], first.to_uppercase(), &text[at + first.len_utf8()..])
}

fn unspaced(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x30FF | 0x3400..=0x9FFF | 0xFF00..=0xFFEF)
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
        // A comma or full stop belongs to the word before it.
        Some(_) if piece.starts_with([',', '.', ';', ':', '!', '?', '।', '、', '，', '。', ')']) => {
            piece.to_string()
        }
        // Chinese and Japanese are written without spaces between sentences.
        Some(c) if unspaced(c) && piece.starts_with(unspaced) => piece.to_string(),
        Some(_) => format!(" {piece}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_follows_the_selected_text_box() {
        use Destination::*;
        // Started from Voiscrption's own window: text still goes to the app the user clicks into.
        assert_eq!(destination(false, Focus::Other, "current"), Focused);
        assert_eq!(destination(false, Focus::Voiscrption, "current"), KeepHere);
        // Started in another app.
        assert_eq!(destination(true, Focus::Start, "original"), Focused);
        assert_eq!(destination(true, Focus::Other, "current"), Focused);
        assert_eq!(destination(true, Focus::Other, "original"), KeepHere);
        assert_eq!(destination(true, Focus::Voiscrption, "original"), BackToStart);
        assert_eq!(destination(true, Focus::None, "current"), KeepHere);
    }

    #[test]
    fn chinese_sentences_are_joined_without_a_space() {
        assert_eq!(join_piece(Some('。'), "我很好"), "我很好");
        assert_eq!(join_piece(Some('.'), "我很好"), " 我很好");
        assert_eq!(join_piece(Some('।'), "मैं"), " मैं");
    }

    #[test]
    fn commas_follow_the_word_before_them() {
        assert_eq!(join_piece(Some('t'), ", and bought two shirts"), ", and bought two shirts");
        assert_eq!(join_piece(Some('t'), "and bought"), " and bought");
        assert_eq!(capitalised(" and bought"), " And bought");
        assert_eq!(capitalised("और"), "और");
        assert_eq!(capitalised("…"), "…");
    }

    #[test]
    fn apps_have_readable_names() {
        let chrome = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
        assert_eq!(app_label(chrome, Some("Google Chrome")), "Google Chrome");
        assert_eq!(app_label(r"D:\Games\GTA5.exe", None), "GTA5");
        assert_eq!(app_label(r"D:\Games\half_life.exe", Some(" ")), "Half life");
        assert_eq!(app_label(r"D:\Games\half_life.exe", Some("launcher.exe")), "Half life");
        assert_eq!(app_label(r"C:\x\WhatsApp.Root.exe", Some("WhatsApp.Root")), "WhatsApp");
    }

    /// Reads the names of this PC's own programs; no window is opened.
    #[cfg(windows)]
    #[test]
    fn the_foreground_app_has_a_name() {
        if let Some(name) = foreground().and_then(app_name) {
            assert!(!name.trim().is_empty());
        }
    }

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
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                    keybd_event, KEYEVENTF_KEYUP, VK_ESCAPE, VK_MENU,
                };
                // Windows also lets a program change the foreground while Alt is held. Esc closes the menu Alt opens.
                keybd_event(VK_MENU as u8, 0, 0, 0);
                let fg_thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
                let me = GetCurrentThreadId();
                AttachThreadInput(me, fg_thread, 1);
                let ok = focus(target);
                AttachThreadInput(me, fg_thread, 0);
                keybd_event(VK_MENU as u8, 0, KEYEVENTF_KEYUP, 0);
                std::thread::sleep(std::time::Duration::from_millis(200));
                keybd_event(VK_ESCAPE as u8, 0, 0, 0);
                keybd_event(VK_ESCAPE as u8, 0, KEYEVENTF_KEYUP, 0);
                assert!(ok, "could not focus Notepad");
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(300));

        let text = "Hello Voiscrption ✓ naïve café 😀\nI went to the market.";
        let outcome = insert_text(Some(target), text, None).expect("insert");
        let InsertOutcome::Inserted(stamp) = outcome else { panic!("{outcome:?}") };
        std::thread::sleep(std::time::Duration::from_millis(700));
        // The sentence goes on: its full stop is taken back.
        let more = insert_text(Some(target), " and bought two shirts.", Some(Goes::After(stamp))).expect("insert");
        assert!(matches!(more, InsertOutcome::Inserted(_)));
        // Something else was typed since `stamp`: nothing may be deleted.
        insert_text(Some(target), " then home.", Some(Goes::After(stamp))).expect("insert");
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
        let want = "Hello Voiscrption ✓ naïve café 😀\r\nI went to the market and bought two shirts. Then home.";
        assert_eq!(got, want);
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
        assert_eq!(insert_text(Some(desktop), "must not be typed", None).unwrap(), InsertOutcome::FocusChanged);
    }

    #[test]
    fn joins_pieces_with_spaces() {
        assert_eq!(join_piece(None, " Hello. "), "Hello.");
        assert_eq!(join_piece(Some('.'), "Next"), " Next");
        assert_eq!(join_piece(Some(' '), "Next"), "Next");
        assert_eq!(join_piece(Some('.'), "   "), "");
    }
}
