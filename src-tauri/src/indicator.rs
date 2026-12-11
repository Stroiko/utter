//! The small "listening" pill: bottom-centre above the taskbar while the user dictates. It never
//! takes focus and clicks pass through it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::anyhow;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

use crate::audio::LevelMeter;
use crate::store::Store;

pub const WINDOW: &str = "indicator";
const WIDTH: f64 = 112.0;
const HEIGHT: f64 = 34.0;
/// Gap above the taskbar.
const MARGIN: f64 = 14.0;
/// How often the level is sent while recording.
const TICK: Duration = Duration::from_millis(50);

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

/// Shared between the dictation thread (state changes) and the level ticker.
#[derive(Clone)]
pub struct Indicator {
    app: AppHandle,
    store: Arc<Store>,
    recording: Arc<AtomicBool>,
}

impl Indicator {
    /// Starts the level ticker. `meter` is the mic's live level.
    pub fn spawn(app: AppHandle, store: Arc<Store>, meter: LevelMeter) -> anyhow::Result<Self> {
        let indicator = Self { app, store, recording: Arc::new(AtomicBool::new(false)) };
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

    /// Follows the dictation state: shown while recording and transcribing, hidden otherwise.
    pub fn on_state(&self, state: &str) {
        let mode = mode_for(state);
        let enabled = self.store.show_indicator().unwrap_or(true);
        self.recording.store(enabled && mode == Some("listening"), Ordering::Relaxed);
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
            _ => {
                let _ = window.hide();
            }
        }
    }

    /// Bottom-centre (above the taskbar) of the screen the mouse is on, so it shows where the user
    /// is working; the primary screen if that can't be found.
    fn place(&self) -> anyhow::Result<()> {
        let window = self.app.get_webview_window(WINDOW).ok_or_else(|| anyhow!("indicator window missing"))?;
        let under_cursor = self.app.cursor_position().ok().and_then(|p| self.app.monitor_from_point(p.x, p.y).ok().flatten());
        let monitor = match under_cursor {
            Some(m) => m,
            None => self.app.primary_monitor()?.ok_or_else(|| anyhow!("no monitor"))?,
        };
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let (w, h, m) = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32, (MARGIN * scale) as i32);
        let x = area.position.x + (area.size.width as i32 - w) / 2;
        let y = area.position.y + area.size.height as i32 - h - m;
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
}
