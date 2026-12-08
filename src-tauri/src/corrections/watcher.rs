//! The correction watcher thread: after each paste, watch that span; when a word is fixed, check
//! the fix against the dictation's audio before offering it.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::diff::Correction;
use super::session::{Field, Session, Step, POLL_EVERY};
use super::uia;
use crate::engine::{Engine, MAX_RETRY_SAMPLES};
use crate::store::Store;

/// Wait after a paste before looking at the field (the paste lands, the clipboard is restored).
const SETTLE: Duration = Duration::from_millis(500);

/// One paste to watch.
pub struct WatchRequest {
    pub dictation_id: i64,
    pub pasted: String,
    /// The process Utter pasted into; focus in any other process is never read.
    pub target_pid: u32,
    /// The dictation's audio, kept in memory only for this watch.
    pub samples: Arc<Vec<f32>>,
}

/// A verified correction to offer the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub id: u64,
    pub dictation_id: i64,
    pub from: String,
    pub to: String,
}

/// Words the user said "Not now" to this session (lowercase). Shared with the prompt.
pub type Declined = Arc<Mutex<HashSet<String>>>;

/// Worth checking? Not if the word is already in the dictionary or was declined this session.
pub fn should_verify(c: &Correction, dictionary: &[String], declined: &HashSet<String>) -> bool {
    let to = c.to.to_lowercase();
    !declined.contains(&to) && !dictionary.iter().any(|w| w.to_lowercase() == to)
}

/// Did re-transcribing with the word boosted produce it, as a whole word, with the user's casing?
pub fn verified(c: &Correction, retranscribed: &str) -> bool {
    let is_word_char = |ch: char| ch.is_alphanumeric() || ch == '\'' || ch == '-';
    retranscribed.match_indices(c.to.as_str()).any(|(i, m)| {
        let before = retranscribed[..i].chars().next_back();
        let after = retranscribed[i + m.len()..].chars().next();
        !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
    })
}

pub struct Watcher {
    tx: Sender<(u64, WatchRequest)>,
    generation: Arc<AtomicU64>,
}

impl Watcher {
    pub fn spawn(engine: Engine, store: Arc<Store>, declined: Declined, on_suggest: Box<dyn Fn(Suggestion) + Send>) -> anyhow::Result<Self> {
        let (tx, rx) = mpsc::channel::<(u64, WatchRequest)>();
        let generation = Arc::new(AtomicU64::new(0));
        let current = generation.clone();
        std::thread::Builder::new().name("utter-corrections".into()).spawn(move || {
            if !uia::init_thread() {
                log::warn!("corrections: UI Automation unavailable; learning from corrections is off");
                return;
            }
            let mut next_id = 0u64;
            for (watch_gen, req) in rx {
                let superseded = || current.load(Ordering::SeqCst) != watch_gen;
                if superseded() {
                    continue;
                }
                if let Some(c) = watch(&store, &req, &superseded) {
                    if let Some(s) = check(&engine, &store, &declined, &req, c, &mut next_id) {
                        on_suggest(s);
                    }
                }
            }
        })?;
        Ok(Self { tx, generation })
    }

    /// Starts watching a paste. Any earlier watch ends.
    pub fn watch(&self, req: WatchRequest) {
        let watch_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.tx.send((watch_gen, req));
    }
}

/// Sleeps in short steps so a newer paste can cut the wait short. Returns false if superseded.
fn pause(d: Duration, superseded: &dyn Fn() -> bool) -> bool {
    let until = Instant::now() + d;
    while Instant::now() < until {
        if superseded() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50).min(until - Instant::now()));
    }
    !superseded()
}

/// Watches one paste. Returns the user's word fix, if any.
fn watch(store: &Store, req: &WatchRequest, superseded: &dyn Fn() -> bool) -> Option<Correction> {
    match store.learn_corrections() {
        Ok(true) => {}
        Ok(false) => {
            log::info!("corrections: off");
            return None;
        }
        Err(e) => {
            log::error!("corrections: reading the setting failed ({e:#}); not watching");
            return None;
        }
    }
    if !pause(SETTLE, superseded) {
        return None;
    }
    let Some(mut field) = uia::capture_focused(req.target_pid) else {
        log::info!("corrections: watching (field found: no)");
        return None;
    };
    let field: &mut dyn Field = &mut field;
    let Some(mut session) = Session::start(field, &req.pasted, Instant::now(), &mut |d| std::thread::sleep(d)) else {
        log::info!("corrections: watching (field found: yes, paste found: no)");
        return None;
    };
    log::info!("corrections: watching (field found: yes)");
    loop {
        if !pause(POLL_EVERY, superseded) {
            return None;
        }
        if !matches!(store.learn_corrections(), Ok(true)) {
            log::info!("corrections: off");
            return None;
        }
        let text = field.read();
        if let Step::Done(c) = session.observe(text.as_deref(), Instant::now()) {
            return c;
        }
    }
}

/// Verifies a fix against the audio. Returns the suggestion to show, if it holds up.
fn check(engine: &Engine, store: &Store, declined: &Declined, req: &WatchRequest, c: Correction, next_id: &mut u64) -> Option<Suggestion> {
    let words = c.to.split_whitespace().count();
    let dictionary: Vec<String> = store.words().map(|w| w.into_iter().map(|w| w.word).collect()).unwrap_or_default();
    let skip = {
        let declined = declined.lock().unwrap_or_else(|e| e.into_inner());
        !should_verify(&c, &dictionary, &declined)
    };
    if skip || req.samples.len() > MAX_RETRY_SAMPLES {
        log::info!("corrections: candidate ({words} word(s)) skipped");
        return None;
    }
    match engine.retranscribe_with(req.samples.to_vec(), vec![c.to.clone()]) {
        Ok(text) if verified(&c, &text) => {
            log::info!("corrections: candidate ({words} word(s)) verified");
            *next_id += 1;
            Some(Suggestion { id: *next_id, dictation_id: req.dictation_id, from: c.from, to: c.to })
        }
        Ok(_) => {
            log::info!("corrections: candidate ({words} word(s)) rejected by the audio check");
            None
        }
        Err(e) => {
            log::info!("corrections: candidate ({words} word(s)) skipped; check failed: {e:#}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(to: &str) -> Correction {
        Correction { from: "reducibility".into(), to: to.into() }
    }

    #[test]
    fn should_verify_skips_known_and_declined_words() {
        let dict = vec!["Medusa".to_string()];
        let mut declined = HashSet::new();
        assert!(!should_verify(&c("medusa"), &dict, &declined), "already in the dictionary");
        assert!(should_verify(&c("Tauri"), &dict, &declined));
        declined.insert("tauri".to_string());
        assert!(!should_verify(&c("Tauri"), &dict, &declined), "declined this session");
    }

    #[test]
    fn verified_needs_whole_word_case_sensitive_match() {
        assert!(verified(&c("Medusa"), "Review the Medusa build."));
        assert!(verified(&c("Medusa"), "Medusa, then ship."));
        assert!(!verified(&c("Medusa"), "Review the Medusas build."));
        assert!(!verified(&c("Medusa"), "Review the medusa build."));
        assert!(!verified(&c("Medusa"), "Review the reducibility build."));
        assert!(verified(&c("Claude Code"), "Open Claude Code now."));
    }
}
