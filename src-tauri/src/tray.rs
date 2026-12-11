//! The tray icon. Closing the main window hides it; Utter keeps running here (the keyboard hook and
//! the warm speech model stay up) until "Quit Utter". Clicking the icon opens the window again.
//! The first time a close hides the window, a small notice says where Utter went.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::anyhow;
use tauri::menu::MenuBuilder;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

use crate::store::Store;

const ID: &str = "main";
const OPEN: &str = "open";
const QUIT: &str = "quit";

/// Whether the main window stays hidden at startup: Windows started Utter at sign-in and there is
/// a tray icon to open it from. Managed as app state.
pub struct StartsInTray(pub bool);

/// Should a hidden main window be left hidden (by its page, which shows it once it's coloured)?
/// Yes if Utter started in the tray, or the user has since closed the window to it.
pub fn stays_in_tray(app: &AppHandle) -> bool {
    app.try_state::<StartsInTray>().is_some_and(|s| s.0) || closed_to_tray()
}

/// Adds Utter's icon to the tray: a left click opens the window, a right click offers Open and Quit.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let menu = MenuBuilder::new(app).text(OPEN, "Open Utter").separator().text(QUIT, "Quit Utter").build()?;
    TrayIconBuilder::with_id(ID)
        // The sidebar's bars on their own (tray-icon.svg), which read better this small than the app icon.
        .icon(tauri::include_image!("icons/tray.png"))
        .tooltip("Utter")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN => show_main(app),
            QUIT => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// Is there a tray icon to bring a hidden window back from?
pub fn present(app: &AppHandle) -> bool {
    app.tray_by_id(ID).is_some()
}

/// Does closing the main window hide it in the tray (rather than quit)? Yes unless the user
/// turned that off in Settings, or there's no tray icon to come back from.
pub fn keeps_running_on_close(app: &AppHandle) -> bool {
    present(app) && app.try_state::<Arc<Store>>().is_none_or(|store| store.close_to_tray().unwrap_or(true))
}

/// Set once a close has hidden the window: from then on, a hidden window is the user's doing.
static CLOSED_TO_TRAY: AtomicBool = AtomicBool::new(false);

/// Has the user closed the window to the tray in this run? Whatever shows a window that never
/// showed itself at startup (the fallback timer, the page) must then leave it hidden.
pub fn closed_to_tray() -> bool {
    CLOSED_TO_TRAY.load(Ordering::Relaxed)
}

/// What closing the main window does while Utter keeps running: hides it, and the first time
/// ever says where Utter went.
pub fn close_to_tray(main: &tauri::Window) {
    CLOSED_TO_TRAY.store(true, Ordering::Relaxed);
    // Closed while minimised (from the taskbar). The window library only notices a minimise it
    // was told about, not one Windows did itself (Win+D, Win+M); hiding a window it wrongly
    // believes is restored leaves it stuck off-screen. `minimize` on a minimised window changes
    // nothing on screen, it only brings the library's record up to date.
    if main.is_minimized().unwrap_or(false) {
        let _ = main.minimize();
    }
    let _ = main.hide();
    notice_once(main.app_handle());
}

/// Brings the main window to the front, from the tray or the taskbar.
pub fn show_main(app: &AppHandle) {
    close_notice(app);
    if let Some(main) = app.get_webview_window("main") {
        // Shown first: restoring a hidden window would flash it up, hide it, and show it again.
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

/// Quits Utter. What it started is stopped as the app exits (`run` in lib.rs).
pub fn quit(app: &AppHandle) {
    app.exit(0);
}

/// The notice window's label.
pub const NOTICE_WINDOW: &str = "traynotice";
/// How long the notice stays up if the user doesn't click "Got it".
const NOTICE_SHOW_FOR: Duration = Duration::from_secs(20);
const NOTICE_WIDTH: f64 = 380.0;
const NOTICE_HEIGHT: f64 = 104.0;
const NOTICE_MARGIN: f64 = 16.0;

/// The first time closing the window hides Utter in the tray, says so in a small card by the
/// tray: "Utter is still running". Once ever, so the window exists only for that one showing.
fn notice_once(app: &AppHandle) {
    let Some(store) = app.try_state::<Arc<Store>>() else { return };
    // If the answer can't be read or saved, stay quiet rather than show it at every close.
    if store.tray_notice_seen().unwrap_or(true) || store.set_tray_notice_seen().is_err() {
        return;
    }
    let app = app.clone();
    // Off the main thread: building a window inside a window event handler deadlocks on Windows.
    let _ = std::thread::Builder::new().name("utter-tray-notice".into()).spawn(move || {
        if let Err(e) = create_notice(&app) {
            log::warn!("tray: could not create the notice: {e:#}");
            return;
        }
        std::thread::sleep(NOTICE_SHOW_FOR);
        close_notice(&app);
    });
}

/// Hidden until its page says it's ready (`show_notice`). It never takes focus.
fn create_notice(app: &AppHandle) -> tauri::Result<()> {
    // The theme's page colour behind the page, so the card doesn't flash white as it appears.
    let page = crate::theme::page_color(&app.try_state::<Arc<Store>>().map(|s| s.theme()).unwrap_or_default());
    WebviewWindowBuilder::new(app, NOTICE_WINDOW, WebviewUrl::App("traynotice.html".into()))
        .title("Utter")
        .background_color(tauri::window::Color(page.0, page.1, page.2, 255))
        .inner_size(NOTICE_WIDTH, NOTICE_HEIGHT)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .focused(false)
        .visible(false)
        .build()?;
    Ok(())
}

/// Shows the notice bottom-right of the main screen, next to the tray. Unless the user has
/// already opened Utter again while the notice was loading: then it has nothing left to say.
pub fn show_notice(app: &AppHandle) -> anyhow::Result<()> {
    let window = app.get_webview_window(NOTICE_WINDOW).ok_or_else(|| anyhow!("notice window missing"))?;
    if app.get_webview_window("main").is_some_and(|main| main.is_visible().unwrap_or(false)) {
        close_notice(app);
        return Ok(());
    }
    if let Some(monitor) = app.primary_monitor()? {
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let (w, h, m) = ((NOTICE_WIDTH * scale) as i32, (NOTICE_HEIGHT * scale) as i32, (NOTICE_MARGIN * scale) as i32);
        let x = area.position.x + area.size.width as i32 - w - m;
        let y = area.position.y + area.size.height as i32 - h - m;
        window.set_position(PhysicalPosition::new(x, y))?;
    }
    window.show()?;
    Ok(())
}

/// Takes the notice away for good ("Got it", its time is up, or the user opened Utter again).
pub fn close_notice(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(NOTICE_WINDOW) {
        let _ = window.destroy();
    }
}
