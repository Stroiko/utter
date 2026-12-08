//! The correction watcher thread: after each paste, watch that span; when a word is fixed, check
//! the fix against the dictation's audio before offering it.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::diff::Correction;
use super::sound::sounds_alike;
use super::session::{Field, Session, Step, POLL_EVERY};
use super::uia;
use crate::engine::Engine;
use crate::store::Store;

/// Only dictations up to 20 s are watched. The audio check runs on the dictation thread, so a
/// hotkey press during it waits; on CPU this keeps that wait under about a second.
pub const MAX_CHECK_SAMPLES: usize = 20 * 16_000;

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

/// Whole-word, case-sensitive occurrences of `word` in `text`. A possessive counts ("Logiwa's"
/// is an occurrence of "Logiwa").
fn count_word(text: &str, word: &str) -> usize {
    let is_word_char = |ch: char| ch.is_alphanumeric() || ch == '\'' || ch == '-';
    text.match_indices(word)
        .filter(|(i, m)| {
            let before = text[..*i].chars().next_back();
            let rest = &text[i + m.len()..];
            let rest = rest.strip_prefix("'s").or_else(|| rest.strip_prefix("’s")).unwrap_or(rest);
            let after = rest.chars().next();
            !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
        })
        .count()
}

/// Did re-transcribing with the word boosted hear the new word *in place of* the old one? The new
/// word (with the user's casing) must appear more often than in the paste, and the old one less.
/// A style edit ("the" -> "a") fails: the audio still says "the".
pub fn verified(c: &Correction, pasted: &str, retranscribed: &str) -> bool {
    count_word(retranscribed, &c.to) > count_word(pasted, &c.to) && count_word(retranscribed, &c.from) < count_word(pasted, &c.from)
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
    let mut field = match uia::capture_focused(req.target_pid) {
        Ok(field) => field,
        Err(uia::Miss::OtherProcess(pid)) => {
            let name = |pid| crate::foreground::process_name_of_pid(pid).unwrap_or_else(|| "?".into());
            log::info!("corrections: watching (field found: no; focus is in {} but Utter pasted into {})", name(pid), name(req.target_pid));
            return None;
        }
        Err(miss) => {
            log::info!("corrections: watching (field found: no; {miss:?})");
            return None;
        }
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
            if c.is_none() {
                let why = if session.saw_edit() { "the edit wasn't a swap of 1-3 words" } else { "no edit" };
                log::info!("corrections: watch ended ({why})");
            }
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
    if skip || req.samples.len() > MAX_CHECK_SAMPLES {
        log::info!("corrections: candidate ({words} word(s)) skipped");
        return None;
    }
    match engine.retranscribe_with(req.samples.to_vec(), vec![c.to.clone()]) {
        Ok(text) => match judge(&c, &req.pasted, &text) {
            Some(why) => {
                log::info!("corrections: candidate ({words} word(s)) accepted ({why})");
                *next_id += 1;
                Some(Suggestion { id: *next_id, dictation_id: req.dictation_id, from: c.from, to: c.to })
            }
            None => {
                log::info!("corrections: candidate ({words} word(s)) rejected (not heard, doesn't sound alike)");
                None
            }
        },
        Err(e) => {
            log::info!("corrections: candidate ({words} word(s)) skipped; check failed: {e:#}");
            None
        }
    }
}

/// Offer the fix? Yes if the re-listen heard the new word. If it couldn't (the engine only boosts a
/// word the model has started writing), yes if the new word looks like a name or term and sounds
/// like the old one. Ordinary words never take that path: for a grammar fix ("is" -> "was") the
/// audio check fails because the audio really says "is". Returns why, for the log.
pub fn judge(c: &Correction, pasted: &str, retranscribed: &str) -> Option<&'static str> {
    if verified(c, pasted, retranscribed) {
        Some("heard in the audio")
    } else if looks_like_a_name(&c.to, starts_sentence(pasted, &c.from)) && sounds_alike(&c.from, &c.to) {
        Some("sounds alike")
    } else {
        None
    }
}

/// A name or term, not an ordinary word: a digit, a capital inside a word ("GitHub", "iPhone"), or a
/// capital first letter that isn't just because it starts a sentence.
fn looks_like_a_name(to: &str, at_sentence_start: bool) -> bool {
    to.split_whitespace().enumerate().any(|(i, w)| {
        let mut chars = w.chars();
        let first_upper = chars.next().is_some_and(char::is_uppercase);
        let inner_upper = chars.any(char::is_uppercase);
        w.chars().any(|c| c.is_ascii_digit()) || inner_upper || (first_upper && !(i == 0 && at_sentence_start))
    })
}

/// Does `word` first appear at the start of a sentence in `text`?
fn starts_sentence(text: &str, word: &str) -> bool {
    match text.find(word) {
        Some(i) => text[..i].trim_end().chars().next_back().is_none_or(|c| matches!(c, '.' | '!' | '?')),
        None => false,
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

    const PASTED: &str = "Review the reducibility build.";

    #[test]
    fn verified_needs_whole_word_case_sensitive_match() {
        assert!(verified(&c("Medusa"), PASTED, "Review the Medusa build."));
        assert!(verified(&c("Medusa"), "reducibility, then ship.", "Medusa, then ship."));
        assert!(!verified(&c("Medusa"), PASTED, "Review the Medusas build."));
        assert!(!verified(&c("Medusa"), PASTED, "Review the medusa build."));
        assert!(!verified(&c("Medusa"), PASTED, "Review the reducibility build."));
        let cc = Correction { from: "cloud code".into(), to: "Claude Code".into() };
        assert!(verified(&cc, "Open cloud code now.", "Open Claude Code now."));
    }

    #[test]
    fn judge_falls_back_to_sounds_alike() {
        let tauri = Correction { from: "Atari".into(), to: "Tauri".into() };
        let pasted = "We are building it with Atari.";
        assert_eq!(judge(&tauri, pasted, pasted), Some("sounds alike"), "the engine can't re-hear it");
        assert_eq!(judge(&tauri, pasted, "We are building it with Tauri."), Some("heard in the audio"));
        let style = Correction { from: "big".into(), to: "large".into() };
        assert_eq!(judge(&style, "a big box", "a big box"), None);
    }

    #[test]
    fn grammar_and_spelling_fixes_are_never_offered_as_sounding_alike() {
        // The audio still says the original word, so only the fallback could let these through.
        let pairs = [
            ("is", "was"), ("has", "was"), ("this", "these"), ("that", "what"), ("then", "than"),
            ("their", "there"), ("were", "where"), ("to", "too"), ("of", "off"), ("your", "you're"),
            ("walk", "walked"), ("run", "running"), ("make", "makes"), ("user", "users"),
            ("big", "bigger"), ("want", "wanted"), ("send", "sent"), ("could", "would"),
            ("get", "got"), ("now", "new"), ("the", "they"), ("accept", "except"), ("form", "from"),
            ("not", "note"), ("one", "won"), ("for", "four"), ("will", "we'll"),
        ];
        for (from, to) in pairs {
            let c = Correction { from: from.into(), to: to.into() };
            let pasted = format!("so {from} it goes");
            assert_eq!(judge(&c, &pasted, &pasted), None, "{from} -> {to}");
        }
        // Capitalised only because it starts the sentence: still a grammar fix.
        let c = Correction { from: "Is".into(), to: "Was".into() };
        assert_eq!(judge(&c, "Is it done? Yes.", "Is it done? Yes."), None);
        let c = Correction { from: "Then".into(), to: "Than".into() };
        assert_eq!(judge(&c, "Done. Then more.", "Done. Then more."), None);
    }

    #[test]
    fn names_and_terms_still_get_the_fallback() {
        for (from, to, pasted) in [
            ("Atari", "Tauri", "We are building it with Atari."),
            ("Siaban", "Siobhan", "Ask Siaban about it."),
            ("type script", "TypeScript", "Written in type script now."),
            ("git hub", "GitHub", "Push it to git hub today."),
            ("Lagiwa's", "Logiwa's", "Check Lagiwa's API."),
        ] {
            let c = Correction { from: from.into(), to: to.into() };
            assert_eq!(judge(&c, pasted, pasted), Some("sounds alike"), "{from} -> {to}");
        }
    }

    #[test]
    fn verified_accepts_a_possessive_of_the_new_word() {
        let c = Correction { from: "Lodule's".into(), to: "Logiwa".into() };
        assert!(verified(&c, "Lodule's API layer, correct?", "It was Logiwa's API layer, correct?"));
        assert!(verified(&c, "Lodule's API layer.", "It was Logiwa’s API layer."));
        assert!(!verified(&c, "Lodule's API layer.", "It was Logiwasa API layer."));
    }

    #[test]
    fn verified_needs_the_new_word_to_replace_the_old_one() {
        // "the" -> "a" when "a" is already in the sentence: the audio still says "the".
        let a = Correction { from: "the".into(), to: "a".into() };
        assert!(!verified(&a, "put the box in a corner", "put the box in a corner"));
        // The boosted word shows up, but the old word is still heard too.
        assert!(!verified(&c("Medusa"), PASTED, "Review the reducibility Medusa build."));
    }
}
