//! The main window draws its own title bar (no Windows frame). Windows 11 still outlines
//! undecorated windows, in the accent colour when "show accent colour on title bars and window
//! borders" is on; this turns that outline off.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE};

/// Removes the coloured outline Windows draws around `window`. Older Windows versions don't have
/// the setting; that's logged and ignored.
pub fn hide_border(window: &tauri::WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else {
        log::warn!("window: no handle; border left as Windows draws it");
        return;
    };
    let hwnd = HWND(hwnd.0 as *mut core::ffi::c_void);
    let none = DWMWA_COLOR_NONE;
    let result = unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &none as *const u32 as *const core::ffi::c_void, std::mem::size_of::<u32>() as u32)
    };
    if let Err(e) = result {
        log::warn!("window: could not turn off the border ({e}); Windows 10 has no such setting");
    }
}
