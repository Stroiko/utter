//! The "Add this word?" prompt: which suggestion is showing, and what Add / Not now do.

use std::sync::Mutex;
use std::time::Duration;

use anyhow::anyhow;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

use super::watcher::{Declined, Suggestion};
use crate::history;
use crate::store::{Store, WordSource};

/// Managed state shared by the watcher (offers) and the prompt window (answers).
pub struct Suggestions {
    current: Mutex<Option<Suggestion>>,
    declined: Declined,
}

impl Suggestions {
    pub fn new(declined: Declined) -> Self {
        Self { current: Mutex::new(None), declined }
    }

    fn current(&self) -> std::sync::MutexGuard<'_, Option<Suggestion>> {
        self.current.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Makes `s` the suggestion on show, replacing any earlier one.
    pub fn put(&self, s: Suggestion) {
        *self.current() = Some(s);
    }

    /// The suggestion on show, if any.
    pub fn showing(&self) -> Option<Suggestion> {
        self.current().clone()
    }

    /// Takes the suggestion `id` off show. `None` if it already went (timed out or replaced).
    fn take(&self, id: u64) -> Option<Suggestion> {
        let mut current = self.current();
        if current.as_ref().is_some_and(|s| s.id == id) { current.take() } else { None }
    }

    /// "Add": the word goes into the dictionary, and the dictation's text gets the fix.
    pub fn accept(&self, store: &Store, id: u64) -> anyhow::Result<Suggestion> {
        let s = self.take(id).ok_or_else(|| anyhow!("That suggestion has expired"))?;
        store.add_word(&s.to, WordSource::Correction)?;
        if store.dictation(s.dictation_id)?.is_some() {
            history::apply_correction(store, s.dictation_id, &s.from, &s.to)?;
        }
        Ok(s)
    }

    /// "Not now": hides it, and the word isn't offered again this session.
    pub fn dismiss(&self, id: u64) -> Option<Suggestion> {
        let s = self.take(id)?;
        self.declined.lock().unwrap_or_else(|e| e.into_inner()).insert(s.to.to_lowercase());
        Some(s)
    }

    /// The prompt timed out: hide it without declining the word.
    pub fn expire(&self, id: u64) -> bool {
        self.take(id).is_some()
    }
}

/// The prompt window's label.
pub const WINDOW: &str = "suggest";
/// How long the prompt stays up if the user ignores it.
const SHOW_FOR: Duration = Duration::from_secs(10);
const WIDTH: f64 = 360.0;
const HEIGHT: f64 = 96.0;
const MARGIN: f64 = 16.0;

/// Creates the hidden prompt window. It can never take focus, so typing carries on in the app
/// the user is in while it shows.
pub fn create_window(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("suggest.html".into()))
        .title("Utter")
        .inner_size(WIDTH, HEIGHT)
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

/// Shows a verified suggestion bottom-right for `SHOW_FOR`, then hides it if still unanswered.
pub fn offer(app: &AppHandle, s: Suggestion) {
    let id = s.id;
    app.state::<Suggestions>().put(s.clone());
    let _ = app.emit_to(WINDOW, "utter://suggestion", &s);
    if let Err(e) = show(app) {
        log::warn!("corrections: could not show the prompt: {e:#}");
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new().name("utter-suggest-timeout".into()).spawn(move || {
        std::thread::sleep(SHOW_FOR);
        if app.state::<Suggestions>().expire(id) {
            hide(&app);
        }
    });
}

fn show(app: &AppHandle) -> anyhow::Result<()> {
    let window = app.get_webview_window(WINDOW).ok_or_else(|| anyhow!("prompt window missing"))?;
    if let Some(monitor) = app.primary_monitor()? {
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        let (w, h, m) = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32, (MARGIN * scale) as i32);
        let x = area.position.x + area.size.width as i32 - w - m;
        let y = area.position.y + area.size.height as i32 - h - m;
        window.set_position(PhysicalPosition::new(x, y))?;
    }
    window.show()?;
    Ok(())
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::NewDictation;

    fn setup(text: &str) -> (Store, i64, Suggestions, Declined) {
        let store = Store::open_in_memory().unwrap();
        let id = store.add_dictation(&NewDictation { created_at: 1, text, app: None, audio_ms: 1, asr_ms: 1, pasted: true, spoken: None }).unwrap();
        let declined = Declined::default();
        (store, id, Suggestions::new(declined.clone()), declined)
    }

    fn medusa(id: u64, dictation_id: i64) -> Suggestion {
        Suggestion { id, dictation_id, from: "reducibility".into(), to: "Medusa".into() }
    }

    #[test]
    fn accept_adds_correction_word_and_updates_history() {
        let (store, d, sug, _) = setup("Review the reducibility build.");
        sug.put(medusa(1, d));
        sug.accept(&store, 1).unwrap();
        let w = &store.words().unwrap()[0];
        assert_eq!((w.word.as_str(), w.source), ("Medusa", WordSource::Correction));
        assert_eq!(store.dictation(d).unwrap().unwrap().corrected.as_deref(), Some("Review the Medusa build."));
        assert_eq!(sug.showing(), None);
    }

    #[test]
    fn accept_still_adds_the_word_if_the_dictation_was_deleted() {
        let (store, d, sug, _) = setup("Review the reducibility build.");
        store.delete_dictation(d).unwrap();
        sug.put(medusa(1, d));
        sug.accept(&store, 1).unwrap();
        assert_eq!(store.words().unwrap().len(), 1);
    }

    #[test]
    fn accept_with_stale_id_is_an_error() {
        let (store, d, sug, _) = setup("Review the reducibility build.");
        sug.put(medusa(1, d));
        sug.put(medusa(2, d));
        assert!(sug.accept(&store, 1).is_err());
        assert!(store.words().unwrap().is_empty());
        assert!(sug.expire(2));
        assert!(sug.accept(&store, 2).is_err(), "timed out");
    }

    #[test]
    fn dismiss_remembers_declined_word() {
        let (_, d, sug, declined) = setup("x");
        sug.put(medusa(1, d));
        assert!(sug.dismiss(1).is_some());
        assert!(declined.lock().unwrap().contains("medusa"));
        assert_eq!(sug.showing(), None);
        sug.put(medusa(2, d));
        assert!(sug.expire(2));
        assert_eq!(declined.lock().unwrap().len(), 1, "a timeout doesn't decline");
    }
}
