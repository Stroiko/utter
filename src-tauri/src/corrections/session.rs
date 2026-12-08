//! One watch over one pasted span: when has the user finished editing, and what did they fix?
//! Pure logic over a `Field` (UI Automation in the app, fakes in tests).

use std::time::{Duration, Instant};

use super::diff::{find_correction, Correction};
use super::span::{anchor, locate, Anchors};

/// How long after a paste the field is watched.
pub const WATCH_FOR: Duration = Duration::from_secs(30);
/// How often the field is re-read during a watch.
pub const POLL_EVERY: Duration = Duration::from_millis(750);
/// Reads at the start, waiting for the paste to show up in the field.
const START_ATTEMPTS: usize = 3;
const START_RETRY: Duration = Duration::from_millis(300);

/// The focused text field the paste went into.
pub trait Field {
    fn is_password(&self) -> bool;
    /// The field's whole text, or `None` if it can't be read any more.
    fn read(&mut self) -> Option<String>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Continue,
    /// The watch is over. `Some` when the user replaced a word.
    Done(Option<Correction>),
}

pub struct Session {
    pasted: String,
    anchors: Anchors,
    started: Instant,
    /// The latest span that differs from the paste.
    last_edit: Option<String>,
}

impl Session {
    /// Finds the pasted text in the field (it can take a moment to land). `None` for password
    /// fields, which are never read, or if the paste never shows up.
    pub fn start(field: &mut dyn Field, pasted: &str, now: Instant, wait: &mut dyn FnMut(Duration)) -> Option<Session> {
        if field.is_password() {
            return None;
        }
        for attempt in 0..START_ATTEMPTS {
            if attempt > 0 {
                wait(START_RETRY);
            }
            if let Some(anchors) = field.read().and_then(|text| anchor(&text, pasted)) {
                return Some(Session { pasted: pasted.trim().to_string(), anchors, started: now, last_edit: None });
            }
        }
        None
    }

    /// Did the user change the pasted text at all (for the log: "no edit" vs "not a word fix")?
    pub fn saw_edit(&self) -> bool {
        self.last_edit.is_some()
    }

    fn finish(&self) -> Step {
        Step::Done(self.last_edit.as_deref().and_then(|e| find_correction(&self.pasted, e)))
    }

    /// Feed one read of the field. The watch ends when an edit holds for two reads in a row and is
    /// a word fix, when the span disappears (e.g. a chat sent the message), or after `WATCH_FOR`.
    pub fn observe(&mut self, field_text: Option<&str>, now: Instant) -> Step {
        if now.duration_since(self.started) >= WATCH_FOR {
            return self.finish();
        }
        let Some(span) = field_text.and_then(|t| locate(t, &self.anchors)) else {
            return self.finish();
        };
        let span = span.trim();
        if span == self.pasted {
            self.last_edit = None;
            return Step::Continue;
        }
        if self.last_edit.as_deref() == Some(span) {
            if let Some(c) = find_correction(&self.pasted, span) {
                return Step::Done(Some(c));
            }
        } else {
            self.last_edit = Some(span.to_string());
        }
        Step::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Returns queued reads in order, then repeats the last one.
    struct FakeField {
        password: bool,
        reads: VecDeque<Option<String>>,
        last: Option<String>,
    }

    impl FakeField {
        fn new(reads: &[Option<&str>]) -> Self {
            Self { password: false, reads: reads.iter().map(|r| r.map(String::from)).collect(), last: None }
        }
    }

    impl Field for FakeField {
        fn is_password(&self) -> bool {
            self.password
        }
        fn read(&mut self) -> Option<String> {
            assert!(!self.password, "a password field must never be read");
            if let Some(r) = self.reads.pop_front() {
                self.last = r;
            }
            self.last.clone()
        }
    }

    const PASTED: &str = "On the reducibility build.";
    const FIXED: &str = "Hi. On the Medusa build.";

    fn start(field: &mut FakeField, t0: Instant) -> Session {
        Session::start(field, PASTED, t0, &mut |_| {}).expect("session")
    }

    fn medusa() -> Option<Correction> {
        Some(Correction { from: "reducibility".into(), to: "Medusa".into() })
    }

    #[test]
    fn saw_edit_tells_no_change_from_a_rewrite() {
        let t0 = Instant::now();
        let mut f = FakeField::new(&[Some("Hi. On the reducibility build.")]);
        let mut s = start(&mut f, t0);
        assert!(!s.saw_edit());
        assert_eq!(s.observe(Some("Hi. Something else entirely, rewritten."), t0 + POLL_EVERY), Step::Continue);
        assert!(s.saw_edit());
    }

    #[test]
    fn stable_edit_yields_correction() {
        let t0 = Instant::now();
        let mut f = FakeField::new(&[Some("Hi. On the reducibility build.")]);
        let mut s = start(&mut f, t0);
        assert_eq!(s.observe(Some(FIXED), t0 + POLL_EVERY), Step::Continue);
        assert_eq!(s.observe(Some(FIXED), t0 + POLL_EVERY * 2), Step::Done(medusa()));
    }

    #[test]
    fn edit_then_send_yields_last_seen_correction() {
        let t0 = Instant::now();
        let mut f = FakeField::new(&[Some("Hi. On the reducibility build.")]);
        let mut s = start(&mut f, t0);
        assert_eq!(s.observe(Some(FIXED), t0 + POLL_EVERY), Step::Continue);
        assert_eq!(s.observe(Some(""), t0 + POLL_EVERY * 2), Step::Done(medusa()), "chat cleared the box on Enter");
    }

    #[test]
    fn unreadable_field_ends_with_last_seen_correction() {
        let t0 = Instant::now();
        let mut f = FakeField::new(&[Some("Hi. On the reducibility build.")]);
        let mut s = start(&mut f, t0);
        s.observe(Some(FIXED), t0 + POLL_EVERY);
        assert_eq!(s.observe(None, t0 + POLL_EVERY * 2), Step::Done(medusa()));
    }

    #[test]
    fn unchanged_span_until_timeout_yields_none() {
        let t0 = Instant::now();
        let mut f = FakeField::new(&[Some("Hi. On the reducibility build.")]);
        let mut s = start(&mut f, t0);
        let same = "Hi. On the reducibility build.";
        assert_eq!(s.observe(Some(same), t0 + POLL_EVERY), Step::Continue);
        assert_eq!(s.observe(Some(same), t0 + WATCH_FOR), Step::Done(None));
    }

    #[test]
    fn typing_in_progress_waits_for_stability() {
        let t0 = Instant::now();
        let mut f = FakeField::new(&[Some("Hi. On the reducibility build.")]);
        let mut s = start(&mut f, t0);
        assert_eq!(s.observe(Some("Hi. On the M build."), t0 + POLL_EVERY), Step::Continue);
        assert_eq!(s.observe(Some("Hi. On the Med build."), t0 + POLL_EVERY * 2), Step::Continue);
        assert_eq!(s.observe(Some(FIXED), t0 + POLL_EVERY * 3), Step::Continue);
        assert_eq!(s.observe(Some(FIXED), t0 + POLL_EVERY * 4), Step::Done(medusa()));
    }

    #[test]
    fn stable_edit_that_is_not_a_fix_keeps_watching() {
        let t0 = Instant::now();
        let mut f = FakeField::new(&[Some("Hi. On the reducibility build.")]);
        let mut s = start(&mut f, t0);
        let appended = "Hi. On the reducibility build. More";
        // Span ends at the field end, so appended text joins it: an insertion, not a fix.
        let _ = s.observe(Some(appended), t0 + POLL_EVERY);
        assert_eq!(s.observe(Some(appended), t0 + POLL_EVERY * 2), Step::Continue);
    }

    #[test]
    fn password_field_is_never_read() {
        let mut f = FakeField::new(&[Some(PASTED)]);
        f.password = true;
        assert!(Session::start(&mut f, PASTED, Instant::now(), &mut |_| {}).is_none());
    }

    #[test]
    fn start_retries_until_paste_appears() {
        let mut f = FakeField::new(&[Some("Hi. "), None, Some("Hi. On the reducibility build.")]);
        let mut waits = 0;
        assert!(Session::start(&mut f, PASTED, Instant::now(), &mut |_| waits += 1).is_some());
        assert_eq!(waits, 2);
    }

    #[test]
    fn start_gives_up_when_paste_never_appears() {
        let mut f = FakeField::new(&[Some("Hi. ")]);
        assert!(Session::start(&mut f, PASTED, Instant::now(), &mut |_| {}).is_none());
    }
}
