//! The main window draws its own title bar (no Windows frame). Windows 11 still outlines
//! undecorated windows, in the accent colour when "show accent colour on title bars and window
//! borders" is on; this turns that outline off.

use windows::Win32::Foundation::HWND;

use crate::theme::Rgb;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_COLOR_NONE};

/// Removes the coloured outline Windows draws around `window`, and paints the 1 px strip Windows
/// keeps at the top of a frameless window (its title bar, in the accent colour when "show accent
/// colour on title bars" is on) in the theme's page colour. Older Windows versions don't have
/// these settings; that's logged and ignored.
pub fn hide_border(window: &tauri::WebviewWindow, page: Rgb) {
    let Some(hwnd) = handle(window) else { return };
    set_color(hwnd, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
    set_color(hwnd, DWMWA_CAPTION_COLOR, page.colorref());
}

/// Repaints the top strip after a theme change.
pub fn set_caption(window: &tauri::WebviewWindow, page: Rgb) {
    if let Some(hwnd) = handle(window) {
        set_color(hwnd, DWMWA_CAPTION_COLOR, page.colorref());
    }
}

fn handle(window: &tauri::WebviewWindow) -> Option<HWND> {
    match window.hwnd() {
        Ok(hwnd) => Some(HWND(hwnd.0 as *mut core::ffi::c_void)),
        Err(_) => {
            log::warn!("window: no handle; frame left as Windows draws it");
            None
        }
    }
}

fn set_color(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, color: u32) {
    let result = unsafe {
        DwmSetWindowAttribute(hwnd, attribute, &color as *const u32 as *const core::ffi::c_void, std::mem::size_of::<u32>() as u32)
    };
    if let Err(e) = result {
        log::warn!("window: could not set frame colour {} ({e}); Windows 10 has no such setting", attribute.0);
    }
}
