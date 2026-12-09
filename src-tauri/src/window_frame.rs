//! The main window draws its own title bar (no Windows frame). Windows 11 still outlines
//! undecorated windows, in the accent colour when "show accent colour on title bars and window
//! borders" is on; this turns that outline off.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_COLOR_NONE};

/// The page colour (`--ink`, #F4E7D0) as a Windows COLORREF (0x00BBGGRR).
const PAGE_COLOR: u32 = 0x00D0_E7F4;

/// Removes the coloured outline Windows draws around `window`, and paints the 1 px strip Windows
/// keeps at the top of a frameless window (its title bar, in the accent colour when "show accent
/// colour on title bars" is on) in the page colour. Older Windows versions don't have these
/// settings; that's logged and ignored.
pub fn hide_border(window: &tauri::WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else {
        log::warn!("window: no handle; border left as Windows draws it");
        return;
    };
    let hwnd = HWND(hwnd.0 as *mut core::ffi::c_void);
    set_color(hwnd, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
    set_color(hwnd, DWMWA_CAPTION_COLOR, PAGE_COLOR);
}

fn set_color(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, color: u32) {
    let result = unsafe {
        DwmSetWindowAttribute(hwnd, attribute, &color as *const u32 as *const core::ffi::c_void, std::mem::size_of::<u32>() as u32)
    };
    if let Err(e) = result {
        log::warn!("window: could not set frame colour {} ({e}); Windows 10 has no such setting", attribute.0);
    }
}
