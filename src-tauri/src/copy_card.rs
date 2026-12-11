//! The copy card: when a dictation couldn't be pasted (no text box had focus, or the paste may not
//! have landed), it shows what was said bottom-centre with a Copy button, so nothing is lost.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::anyhow;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

use crate::paste::PasteOutcome;

pub const WINDOW: &str = "copycard";
const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 168.0;
/// Sits just above where the listening pill shows (pill height 36 + its 14 gap + 10).
const BOTTOM: f64 = 60.0;
/// Hidden after this long if the page never hid it (it hides itself sooner unless hovered).
const FALLBACK_HIDE: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// Nothing that takes text had focus; the clipboard is untouched.
    NoTextField,
    /// The paste may not have landed; the text is already on the clipboard.
    OnClipboard,
}

impl Reason {
    /// `None` when the paste went through and there's nothing to show.
    pub fn for_outcome(outcome: PasteOutcome) -> Option<Self> {
        match outcome {
            PasteOutcome::Pasted => None,
            PasteOutcome::NoTextField => Some(Self::NoTextField),
            PasteOutcome::LeftOnClipboard => Some(Self::OnClipboard),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Card {
    pub id: u64,
    pub text: String,
    pub reason: Reason,
}

/// Managed state: the card on show.
#[derive(Default)]
pub struct CopyCards {
    current: Mutex<Option<Card>>,
    next_id: AtomicU64,
}

impl CopyCards {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Card>> {
        self.current.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Replaces whatever card was showing.
    pub fn put(&self, text: &str, reason: Reason) -> Card {
        let card = Card { id: self.next_id.fetch_add(1, Ordering::Relaxed) + 1, text: text.to_string(), reason };
        *self.lock() = Some(card.clone());
        card
    }

    pub fn showing(&self) -> Option<Card> {
        self.lock().clone()
    }

    pub fn text_of(&self, id: u64) -> Option<String> {
        self.lock().as_ref().filter(|c| c.id == id).map(|c| c.text.clone())
    }

    /// Takes card `id` off show; false if another card replaced it.
    pub fn close(&self, id: u64) -> bool {
        let mut current = self.lock();
        if current.as_ref().is_some_and(|c| c.id == id) {
            *current = None;
            true
        } else {
            false
        }
    }
}

/// Creates the hidden card window. It never takes focus, so the user's app keeps it.
pub fn create_window(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("copycard.html".into()))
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
    Ok(())
}

/// Shows `text` on the card.
pub fn show(app: &AppHandle, text: &str, reason: Reason) {
    let card = app.state::<CopyCards>().put(text, reason);
    let id = card.id;
    let _ = app.emit_to(WINDOW, "utter://copy-card", &card);
    if let Err(e) = place_and_show(app) {
        log::warn!("copy card: could not show it: {e:#}");
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new().name("utter-copy-card".into()).spawn(move || {
        std::thread::sleep(FALLBACK_HIDE);
        if app.state::<CopyCards>().close(id) {
            hide(&app);
        }
    });
}

/// Bottom-centre of the screen the mouse is on, just above the listening pill.
fn place_and_show(app: &AppHandle) -> anyhow::Result<()> {
    let window = app.get_webview_window(WINDOW).ok_or_else(|| anyhow!("copy card window missing"))?;
    let under_cursor = app.cursor_position().ok().and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten());
    let monitor = match under_cursor {
        Some(m) => m,
        None => app.primary_monitor()?.ok_or_else(|| anyhow!("no monitor"))?,
    };
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let (w, h, b) = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32, (BOTTOM * scale) as i32);
    let x = area.position.x + (area.size.width as i32 - w) / 2;
    let y = area.position.y + area.size.height as i32 - h - b;
    window.set_position(PhysicalPosition::new(x, y))?;
    window.show()?;
    Ok(())
}

pub fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = w.hide();
    }
}

/// Copies to the clipboard the normal way (it shows in Win+V history: the user asked for it).
pub fn copy_to_clipboard(text: &str) -> anyhow::Result<()> {
    arboard::Clipboard::new()?.set_text(text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unpasted_dictations_get_a_card() {
        assert_eq!(Reason::for_outcome(PasteOutcome::Pasted), None);
        assert_eq!(Reason::for_outcome(PasteOutcome::NoTextField), Some(Reason::NoTextField));
        assert_eq!(Reason::for_outcome(PasteOutcome::LeftOnClipboard), Some(Reason::OnClipboard));
    }

    #[test]
    fn a_new_card_replaces_the_old_one() {
        let cards = CopyCards::default();
        let first = cards.put("one", Reason::NoTextField);
        let second = cards.put("two", Reason::OnClipboard);
        assert_ne!(first.id, second.id);
        assert_eq!(cards.text_of(first.id), None, "the old card can't be copied any more");
        assert_eq!(cards.text_of(second.id).as_deref(), Some("two"));
        assert!(!cards.close(first.id), "closing the old card leaves the new one up");
        assert_eq!(cards.showing(), Some(second.clone()));
        assert!(cards.close(second.id));
        assert_eq!(cards.showing(), None);
    }
}
