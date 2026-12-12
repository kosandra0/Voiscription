//! The app's windows are transparent and the page rounds their corners, so whatever lies behind the page shows there.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager};

static PLANNED: AtomicBool = AtomicBool::new(false);

/// WebView2 puts an invisible window over the page for touchpads and screen readers. It has scroll bar styles, so Windows
/// can draw a light box in its bottom right corner, where two scroll bars would meet. Behind a rounded corner that box is
/// visible. This clears it and keeps that window from drawing there. Called often: the corner moves with the size, and the
/// window can be made anew.
pub fn clean_corner(app: &AppHandle) {
    if PLANNED.swap(true, Ordering::Relaxed) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Right away, and once more when WebView2 has followed the new size in its own process.
        for wait in [30, 400] {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            PLANNED.store(false, Ordering::Relaxed);
            #[cfg(windows)]
            for hwnd in app.webview_windows().values().filter_map(|w| w.hwnd().ok()) {
                win::clean_corner(hwnd.0 as _);
            }
        }
    });
}

#[cfg(windows)]
mod win {
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        CombineRgn, CreateRectRgn, DeleteObject, GetWindowDC, PatBlt, ReleaseDC, SetWindowRgn, BLACKNESS, RGN_DIFF,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, GetClassNameW, GetSystemMetrics, GetWindowRect, SM_CXVSCROLL, SM_CYHSCROLL,
    };

    const HELPER: &str = "Chrome_RenderWidgetHostHWND";

    unsafe extern "system" fn find(hwnd: HWND, found: LPARAM) -> BOOL {
        let mut name = [0u16; 64];
        let n = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        if String::from_utf16_lossy(&name[..n]) != HELPER {
            return 1;
        }
        *(found as *mut HWND) = hwnd;
        0
    }

    pub fn clean_corner(main: HWND) {
        // SAFETY: plain Win32 calls with handles checked for null; `find` writes only to `helper` during the call; the DC is
        // released; `cut` is deleted and `whole` belongs to Windows once SetWindowRgn has taken it.
        unsafe {
            let mut helper: HWND = std::ptr::null_mut();
            EnumChildWindows(main, Some(find), &mut helper as *mut HWND as LPARAM);
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if helper.is_null() || GetWindowRect(helper, &mut r) == 0 {
                return;
            }
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let (bw, bh) = (GetSystemMetrics(SM_CXVSCROLL) + 8, GetSystemMetrics(SM_CYHSCROLL) + 8);
            if w <= bw || h <= bh {
                return;
            }
            let whole = CreateRectRgn(0, 0, w, h);
            let cut = CreateRectRgn(w - bw, h - bh, w, h);
            CombineRgn(whole, whole, cut, RGN_DIFF);
            DeleteObject(cut as _);
            // Black drawn this way is see-through in a transparent window. Opened up first, or the old limit stops it.
            SetWindowRgn(helper, std::ptr::null_mut(), 0);
            let dc = GetWindowDC(helper);
            if !dc.is_null() {
                PatBlt(dc, w - bw, h - bh, bw, bh, BLACKNESS);
                ReleaseDC(helper, dc);
            }
            if SetWindowRgn(helper, whole, 0) == 0 {
                DeleteObject(whole as _);
            }
        }
    }
}
