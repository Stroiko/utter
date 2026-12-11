//! The small "listening" pill: bottom-centre above the taskbar while the user dictates. It never
//! takes focus and clicks pass through it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::anyhow;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

use crate::audio::LevelMeter;
use crate::store::Store;

pub const WINDOW: &str = "indicator";
/// The pill itself. Its window is larger by a see-through margin, so the pill's shadow isn't cut
/// off. The margins must match the `#root` padding in src/styles.css ("Listening pill").
const PILL_WIDTH: f64 = 96.0;
const PILL_HEIGHT: f64 = 36.0;
const PAD_X: f64 = 20.0;
const PAD_TOP: f64 = 12.0;
/// Also the gap between the pill and the taskbar: the window sits on the work area's bottom edge.
const PAD_BOTTOM: f64 = 14.0;
const WIDTH: f64 = PILL_WIDTH + 2.0 * PAD_X;
const HEIGHT: f64 = PILL_HEIGHT + PAD_TOP + PAD_BOTTOM;
/// How often the level is sent while recording.
const TICK: Duration = Duration::from_millis(30);
/// How long the pill gets to fade out (160 ms in the CSS) before its window hides.
const FADE: Duration = Duration::from_millis(200);

/// What the pill shows for a dictation state; `None` hides it.
pub fn mode_for(state: &str) -> Option<&'static str> {
    match state {
        "recording" => Some("listening"),
        "transcribing" => Some("working"),
        _ => None,
    }
}

/// Creates the hidden pill window.
pub fn create_window(app: &AppHandle) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("indicator.html".into()))
        .title("Utter")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .focused(false)
        .visible(false)
        .build()?;
    window.set_ignore_cursor_events(true)?;
    Ok(())
}

/// Counts the state changes, so a hide that waits for the fade can tell it has been overtaken
/// (the key was pressed again) and must not hide the pill.
#[derive(Clone, Default)]
struct Epoch(Arc<AtomicU64>);

impl Epoch {
    /// Starts a new state and returns its number.
    fn advance(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Whether `n` is still the newest state.
    fn is(&self, n: u64) -> bool {
        self.0.load(Ordering::SeqCst) == n
    }
}

/// Shared between the dictation thread (state changes), the level ticker and delayed hides.
#[derive(Clone)]
pub struct Indicator {
    app: AppHandle,
    store: Arc<Store>,
    recording: Arc<AtomicBool>,
    epoch: Epoch,
    /// Held while a state change or a delayed hide touches the window, so a hide can't land
    /// between a newer state's check and its `show`.
    turn: Arc<Mutex<()>>,
}

impl Indicator {
    /// Starts the level ticker. `meter` is the mic's live level.
    pub fn spawn(app: AppHandle, store: Arc<Store>, meter: LevelMeter) -> anyhow::Result<Self> {
        let indicator = Self {
            app,
            store,
            recording: Arc::new(AtomicBool::new(false)),
            epoch: Epoch::default(),
            turn: Arc::default(),
        };
        let ticker = indicator.clone();
        std::thread::Builder::new().name("utter-indicator".into()).spawn(move || loop {
            std::thread::sleep(TICK);
            // `recording` is only set while the pill is on and showing.
            if ticker.recording.load(Ordering::Relaxed) {
                let _ = ticker.app.emit_to(WINDOW, "utter://level", meter.take());
            }
        })?;
        Ok(indicator)
    }

    /// Follows the dictation state: shown while recording and transcribing; otherwise the pill
    /// fades out and then its window hides.
    pub fn on_state(&self, state: &str) {
        let mode = mode_for(state);
        let enabled = self.store.show_indicator().unwrap_or(true);
        self.recording.store(enabled && mode == Some("listening"), Ordering::Relaxed);
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let this_state = self.epoch.advance();
        let Some(window) = self.app.get_webview_window(WINDOW) else { return };
        match mode {
            Some(mode) if enabled => {
                let _ = self.app.emit_to(WINDOW, "utter://indicator", mode);
                if state == "recording" {
                    if let Err(e) = self.place() {
                        log::warn!("indicator: could not place it: {e:#}");
                    }
                    let _ = window.show();
                }
            }
            None if enabled => {
                let _ = self.app.emit_to(WINDOW, "utter://indicator", "hidden");
                let (epoch, turn, fading) = (self.epoch.clone(), self.turn.clone(), window.clone());
                let hide_after_fade = move || {
                    std::thread::sleep(FADE);
                    let _turn = turn.lock().unwrap_or_else(|e| e.into_inner());
                    if epoch.is(this_state) {
                        let _ = fading.hide();
                    }
                };
                if std::thread::Builder::new().name("utter-indicator-hide".into()).spawn(hide_after_fade).is_err() {
                    let _ = window.hide();
                }
            }
            // Switched off in Settings: gone at once, and faded so it can't flash when it next shows.
            _ => {
                let _ = self.app.emit_to(WINDOW, "utter://indicator", "hidden");
                let _ = window.hide();
            }
        }
    }

    /// Bottom-centre of the screen the mouse is on (the window on the work area's bottom edge, so
    /// the pill is `PAD_BOTTOM` above the taskbar), so it shows where the user is working; the
    /// primary screen if that can't be found.
    fn place(&self) -> anyhow::Result<()> {
        let window = self.app.get_webview_window(WINDOW).ok_or_else(|| anyhow!("indicator window missing"))?;
        let under_cursor = self.app.cursor_position().ok().and_then(|p| self.app.monitor_from_point(p.x, p.y).ok().flatten());
        let monitor = match under_cursor {
            Some(m) => m,
            None => self.app.primary_monitor()?.ok_or_else(|| anyhow!("no monitor"))?,
        };
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let (w, h) = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32);
        let x = area.position.x + (area.size.width as i32 - w) / 2;
        let y = area.position.y + area.size.height as i32 - h;
        window.set_position(PhysicalPosition::new(x, y))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_shows_while_dictating_only() {
        assert_eq!(mode_for("recording"), Some("listening"));
        assert_eq!(mode_for("transcribing"), Some("working"));
        assert_eq!(mode_for("idle"), None);
    }

    #[test]
    fn a_newer_state_cancels_a_pending_hide() {
        let epoch = Epoch::default();
        let hide = epoch.advance();
        assert!(epoch.is(hide), "nothing happened since: hide");
        epoch.advance(); // the key was pressed again during the fade
        assert!(!epoch.is(hide));
    }

    #[test]
    fn the_window_leaves_room_for_the_pill_and_its_shadow() {
        assert_eq!((WIDTH, HEIGHT), (136.0, 62.0));
        assert_eq!(HEIGHT - PAD_TOP - PAD_BOTTOM, 36.0, "the pill's height");
        assert_eq!(PAD_BOTTOM, 14.0, "the pill sits 14 px above the taskbar, as before");
    }
}
