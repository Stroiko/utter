//! The dictation state machine: key down → record → key up → transcribe → paste.
//! Pure logic over the `Recorder`, `Transcriber` and `Paster` traits, so it's tested with fakes.
//!
//! A long dictation is transcribed piece by piece while the key is still held (see `pieces`), so
//! the wait after release stays short however long the user talked.

pub mod pieces;

use std::time::{Duration, Instant};

use crate::asr::Transcriber;
use crate::audio::Recorder;
use crate::paste::{PasteOutcome, Paster, Payload, Target};
use crate::pipeline::pieces::Pieces;
use crate::snippets::expand::expand;
use crate::snippets::Snippet;

/// Presses shorter than this are treated as accidental and discarded.
pub const MIN_PRESS: Duration = Duration::from_millis(500);

/// A recording still running after this long is cancelled (e.g. a key-up Windows never delivered).
pub const MAX_RECORDING: Duration = Duration::from_secs(5 * 60);

#[derive(Debug)]
pub enum State {
    Idle,
    /// `target` is the foreground app at key-down; the paste goes there.
    Recording { started: Instant, target: Target },
    Transcribing,
}

impl State {
    pub fn name(&self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Recording { .. } => "recording",
            State::Transcribing => "transcribing",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DictationResult {
    /// What was pasted (the plain version).
    pub text: String,
    /// The transcript before expansion; `Some` only when a snippet fired.
    pub spoken: Option<String>,
    /// Length of the recorded audio.
    pub audio_ms: u64,
    /// Time spent in speech recognition (for a long dictation, most of it while still recording).
    pub asr_ms: u64,
    /// Key release → paste sent.
    pub total_ms: u64,
    /// False when the transcript was left on the clipboard instead (focus moved, input blocked)
    /// or there was no text box to paste into.
    pub pasted: bool,
    /// What the paste did (`pasted` is `paste == Pasted`).
    pub paste: PasteOutcome,
    /// Foreground process at key-down, e.g. "slack.exe".
    pub app: Option<String>,
    /// The window the text was pasted into (an HWND as an integer).
    pub window: isize,
    /// The recording, 16 kHz mono (saved to history only when the user turned audio saving on).
    pub samples: Vec<f32>,
    /// What smart formatting did. `text` is what was actually pasted.
    pub formatted: FormatOutcome,
}

/// Smart formatting (the optional cleanup model). `None` means unavailable, failed or too slow;
/// the transcript is pasted as it is.
pub trait Formatter: Send {
    fn format(&mut self, text: &str) -> Option<String>;
}

/// Longer dictations than this aren't sent to the cleanup model (it was trained on short ones).
pub const MAX_FORMAT_CHARS: usize = 1200;

/// What smart formatting did with a dictation (for logs; never the text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatOutcome {
    /// Smart formatting is off.
    Off,
    /// Not tried (terminal, too long) or the model gave no answer.
    Skipped,
    /// The model returned the text as it was.
    Unchanged,
    /// The model's version was pasted.
    Applied,
    /// The model changed the words; the transcript was pasted instead.
    Rejected,
}

pub type StateListener = Box<dyn FnMut(&'static str) + Send>;
/// Returns the user's current dictionary. Called once per dictation: at key release, or earlier
/// for a long dictation (when its first piece is transcribed).
pub type VocabularySource = Box<dyn FnMut() -> Vec<String> + Send>;
/// Returns the user's snippets. Called once per dictation, at key release.
pub type SnippetSource = Box<dyn FnMut() -> Vec<Snippet> + Send>;
/// Applies the user's Style for the app the text is going into. Called once per dictation, after
/// smart formatting and before the paste.
pub type Styler = Box<dyn FnMut(&str, &Target) -> String + Send>;
/// Tidies the raw transcript (filler removal) before anything else sees it.
pub type Cleaner = Box<dyn FnMut(&str) -> String + Send>;

pub struct Dictation<R: Recorder, T: Transcriber, P: Paster> {
    recorder: R,
    transcriber: T,
    paster: P,
    min_press: Duration,
    max_recording: Duration,
    state: State,
    listener: Option<StateListener>,
    vocabulary: Option<VocabularySource>,
    snippets: Option<SnippetSource>,
    formatter: Option<Box<dyn Formatter>>,
    styler: Option<Styler>,
    cleaner: Option<Cleaner>,
    /// The dictation being recorded: its audio so far and the part already transcribed.
    pieces: Pieces,
    /// The dictionary for the dictation being recorded, once it has been read.
    dictionary: Option<Vec<String>>,
    /// A piece failed while recording; the rest waits for key release.
    ahead_failed: bool,
}

impl<R: Recorder, T: Transcriber, P: Paster> Dictation<R, T, P> {
    pub fn new(recorder: R, transcriber: T, paster: P, min_press: Duration) -> Self {
        Self { recorder, transcriber, paster, min_press, max_recording: MAX_RECORDING, state: State::Idle, listener: None, vocabulary: None, snippets: None, formatter: None, styler: None, cleaner: None, pieces: Pieces::default(), dictionary: None, ahead_failed: false }
    }

    pub fn set_max_recording(&mut self, max: Duration) {
        self.max_recording = max;
    }

    /// Call periodically (about once a second). Cancels a recording that has run past the maximum,
    /// and transcribes the next piece of a long dictation while the key is still held.
    pub fn on_tick(&mut self) {
        let State::Recording { started, .. } = &self.state else { return };
        if started.elapsed() >= self.max_recording {
            log::warn!("recording exceeded {:?}; cancelled", self.max_recording);
            self.discard();
            self.set_state(State::Idle);
            return;
        }
        self.transcribe_ahead();
    }

    /// Takes the audio recorded since the last call and, if a piece of the dictation is ready,
    /// transcribes it now, so only the end is left to do at key release.
    fn transcribe_ahead(&mut self) {
        let recorded = self.recorder.drain();
        self.pieces.push(&recorded);
        if self.ahead_failed || !self.pieces.ready() {
            return;
        }
        if self.dictionary.is_none() {
            self.dictionary = Some(self.vocabulary.as_mut().map(|f| f()).unwrap_or_default());
        }
        let started = Instant::now();
        match self.pieces.advance(&mut self.transcriber, self.dictionary.as_deref().unwrap_or_default()) {
            Ok(_) => log::debug!("step: a piece transcribed while recording ({} ms)", started.elapsed().as_millis()),
            Err(e) => {
                // Nothing is lost: the piece is tried again at key release.
                log::error!("transcribe while recording: {e:#}");
                self.ahead_failed = true;
            }
        }
    }

    /// Stops recording and drops what was recorded.
    fn discard(&mut self) {
        self.recorder.cancel();
        self.pieces = Pieces::default();
        self.dictionary = None;
        self.ahead_failed = false;
    }

    pub fn set_vocabulary_source(&mut self, source: VocabularySource) {
        self.vocabulary = Some(source);
    }

    pub fn set_snippet_source(&mut self, source: SnippetSource) {
        self.snippets = Some(source);
    }

    pub fn set_cleaner(&mut self, cleaner: Cleaner) {
        self.cleaner = Some(cleaner);
    }

    pub fn set_formatter(&mut self, formatter: Box<dyn Formatter>) {
        self.formatter = Some(formatter);
    }

    /// Runs smart formatting when it applies, returning the text to paste and what happened.
    /// Terminals are skipped (a list would run as commands), and so are long dictations.
    fn format(&mut self, text: String, target: &Target) -> (String, FormatOutcome) {
        let Some(formatter) = self.formatter.as_mut() else { return (text, FormatOutcome::Off) };
        let terminal = target.process_name.as_deref().is_some_and(crate::paste::is_terminal);
        if terminal || text.chars().count() > MAX_FORMAT_CHARS {
            return (text, FormatOutcome::Skipped);
        }
        match formatter.format(&text) {
            None => (text, FormatOutcome::Skipped),
            Some(out) if out.trim() == text => (text, FormatOutcome::Unchanged),
            Some(out) if crate::formatting::guard::check(&text, &out) => (out.trim().to_string(), FormatOutcome::Applied),
            Some(_) => (text, FormatOutcome::Rejected),
        }
    }

    pub fn set_styler(&mut self, styler: Styler) {
        self.styler = Some(styler);
    }

    pub fn set_state_listener(&mut self, listener: StateListener) {
        self.listener = Some(listener);
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    fn set_state(&mut self, state: State) {
        self.state = state;
        let name = self.state.name();
        if let Some(l) = self.listener.as_mut() {
            l(name);
        }
    }

    pub fn on_ptt_down(&mut self, target: Target) {
        self.on_ptt_down_at(target, Instant::now())
    }

    /// `at` is when the key went down. The press length (for `min_press`) counts from then, even
    /// if the event was handled late because the thread was busy (e.g. with a Retry).
    pub fn on_ptt_down_at(&mut self, target: Target, at: Instant) {
        if !matches!(self.state, State::Idle) {
            return;
        }
        log::info!("mic: starting {} ms after key-down", at.elapsed().as_millis());
        if let Err(e) = self.recorder.start() {
            log::error!("could not start recording: {e:#}");
            return;
        }
        self.pieces = Pieces::default();
        self.dictionary = None;
        self.ahead_failed = false;
        self.set_state(State::Recording { started: at, target });
    }

    pub fn on_abort(&mut self) {
        if matches!(self.state, State::Recording { .. }) {
            self.discard();
            self.set_state(State::Idle);
        }
    }

    pub fn on_ptt_up(&mut self) -> Option<DictationResult> {
        let State::Recording { started, target } = std::mem::replace(&mut self.state, State::Idle) else {
            return None;
        };
        if started.elapsed() < self.min_press {
            log::info!("press shorter than {:?}; discarded", self.min_press);
            self.discard();
            self.set_state(State::Idle);
            return None;
        }
        let released = Instant::now();
        log::debug!("step: key released");
        self.set_state(State::Transcribing);
        log::debug!("step: state shown");
        let result = self.finish(released, &target);
        log::debug!("step: finished");
        self.set_state(State::Idle);
        log::debug!("step: idle shown");
        result
    }

    fn finish(&mut self, released: Instant, target: &Target) -> Option<DictationResult> {
        let mut pieces = std::mem::take(&mut self.pieces);
        let dictionary = self.dictionary.take();
        let rest = self.recorder.stop().map_err(|e| log::error!("stop recording: {e:#}")).ok()?;
        pieces.push(&rest);
        log::debug!("step: recording stopped");
        let vocabulary = dictionary.unwrap_or_else(|| self.vocabulary.as_mut().map(|f| f()).unwrap_or_default());
        let done = pieces.finish(&mut self.transcriber, &vocabulary).map_err(|e| log::error!("transcribe: {e:#}")).ok()?;
        let (text, samples) = (done.text, done.samples);
        let audio_ms = samples.len() as u64 * 1000 / 16_000;
        let asr_ms = done.asr.as_millis() as u64;
        if done.pieces > 0 {
            log::info!("long dictation: {} pieces transcribed before the last one", done.pieces);
        }
        log::debug!("step: transcribed");
        // Terminals are left alone (no filler removal, no Style): a command must reach the shell
        // exactly as said ("cd er").
        let terminal = target.process_name.as_deref().is_some_and(crate::paste::is_terminal);
        let text = match self.cleaner.as_mut() {
            Some(clean) if !terminal => clean(&text),
            _ => text,
        };
        if text.is_empty() {
            log::info!("empty transcript ({audio_ms} ms of audio); nothing pasted");
            return None;
        }
        log::debug!("step: cleaned");
        let (text, formatted) = self.format(text, target);
        log::debug!("step: formatted");
        let text = match self.styler.as_mut() {
            Some(style) if !terminal => style(&text, target),
            _ => text,
        };
        log::debug!("step: styled");
        // Snippets expand last, so smart formatting and Style never rewrite the saved text.
        let snippets = self.snippets.as_mut().map(|f| f()).unwrap_or_default();
        let (payload, spoken) = match expand(&text, &snippets) {
            Some(e) => (Payload { plain: e.plain, html: e.html }, Some(text)),
            None => (Payload::plain(text), None),
        };
        log::debug!("step: snippets applied");
        let outcome = self.paster.paste(&payload, target).map_err(|e| log::error!("paste: {e:#}")).ok()?;
        Some(DictationResult {
            text: payload.plain,
            spoken,
            audio_ms,
            asr_ms,
            total_ms: released.elapsed().as_millis() as u64,
            pasted: outcome == PasteOutcome::Pasted,
            paste: outcome,
            app: target.process_name.clone(),
            window: target.window,
            samples,
            formatted,
        })
    }

    /// Pastes `payload` again (Paste last transcript). Refused while a dictation is in progress.
    pub fn paste_again(&mut self, payload: &Payload, target: &Target) -> anyhow::Result<PasteOutcome> {
        if !matches!(self.state, State::Idle) {
            anyhow::bail!("Finish dictating first");
        }
        self.paster.paste(payload, target)
    }

    /// Re-transcribes saved audio (Retry) with the given dictionary, without pasting. Refused while
    /// a dictation is in progress so the hotkey is never kept waiting on the model.
    pub fn retranscribe(&mut self, samples: &[f32], vocabulary: &[String]) -> anyhow::Result<String> {
        if !matches!(self.state, State::Idle) {
            anyhow::bail!("Finish dictating first");
        }
        Ok(self.transcriber.transcribe(samples, vocabulary)?.trim().to_string())
    }
}

/// What Paste last transcript pastes for a history entry whose text is `text`. If a snippet fired
/// (`spoken` is what was said), the snippets are applied to it again, and the formatting is kept
/// when that still gives exactly `text`. Anything else (no snippet, the snippet was since changed
/// or deleted) is pasted as plain text.
pub fn replay(spoken: Option<&str>, snippets: &[Snippet], text: &str) -> Payload {
    match spoken.and_then(|s| expand(s, snippets)) {
        Some(e) if e.plain == text && e.html.is_some() => Payload { plain: e.plain, html: e.html },
        _ => Payload::plain(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asr::Transcriber;
    use crate::audio::Recorder;
    use crate::paste::{PasteOutcome, Paster, Payload, Target};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    type Log = Arc<Mutex<Vec<String>>>;

    struct FakeRecorder(Log);
    impl Recorder for FakeRecorder {
        fn start(&mut self) -> anyhow::Result<()> {
            self.0.lock().unwrap().push("rec.start".into());
            Ok(())
        }
        fn stop(&mut self) -> anyhow::Result<Vec<f32>> {
            self.0.lock().unwrap().push("rec.stop".into());
            Ok(vec![0.0; 16_000])
        }
        fn cancel(&mut self) {
            self.0.lock().unwrap().push("rec.cancel".into());
        }
    }

    struct FakeTranscriber(Log, &'static str);
    impl Transcriber for FakeTranscriber {
        fn transcribe(&mut self, _: &[f32], _: &[String]) -> anyhow::Result<String> {
            self.0.lock().unwrap().push("asr".into());
            Ok(self.1.to_string())
        }
        fn transcribe_words(&mut self, _: &[f32], _: &[String]) -> anyhow::Result<Vec<crate::asr::Word>> {
            unreachable!("a short dictation is transcribed in one pass")
        }
    }

    type Payloads = Arc<Mutex<Vec<Payload>>>;

    /// Logs the plain text into the shared log and records each whole `Payload`.
    struct FakePaster(Log, PasteOutcome, Payloads);
    impl Paster for FakePaster {
        fn paste(&mut self, payload: &Payload, target: &Target) -> anyhow::Result<PasteOutcome> {
            self.2.lock().unwrap().push(payload.clone());
            self.0.lock().unwrap().push(format!("paste({}, {:?})", payload.plain, target.process_name));
            Ok(self.1)
        }
    }

    fn tgt(process: &str) -> Target {
        Target { process_name: Some(process.into()), window: 1 }
    }

    const MIN_PRESS: Duration = Duration::from_millis(50);

    fn dictation(transcript: &'static str) -> (Dictation<FakeRecorder, FakeTranscriber, FakePaster>, Log) {
        let log: Log = Default::default();
        let d = Dictation::new(
            FakeRecorder(log.clone()),
            FakeTranscriber(log.clone(), transcript),
            FakePaster(log.clone(), PasteOutcome::Pasted, Default::default()),
            MIN_PRESS,
        );
        (d, log)
    }

    fn dictation_with_payloads(transcript: &'static str) -> (Dictation<FakeRecorder, FakeTranscriber, FakePaster>, Payloads) {
        let log: Log = Default::default();
        let payloads: Payloads = Default::default();
        let d = Dictation::new(
            FakeRecorder(log.clone()),
            FakeTranscriber(log.clone(), transcript),
            FakePaster(log, PasteOutcome::Pasted, payloads.clone()),
            MIN_PRESS,
        );
        (d, payloads)
    }

    fn snippet(trigger: &str, doc_json: &str) -> Snippet {
        Snippet { id: 1, trigger: trigger.to_string(), doc: serde_json::from_str(doc_json).expect("valid doc") }
    }

    const PLAIN_DOC: &str = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"k@example.com"}]}]}"#;
    const BOLD_DOC: &str = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Kevin","marks":[{"type":"bold"}]}]}]}"#;

    fn hold<T: Transcriber>(d: &mut Dictation<FakeRecorder, T, FakePaster>, target: Option<&str>, ms: u64) -> Option<DictationResult> {
        d.on_ptt_down(target.map(tgt).unwrap_or_default());
        std::thread::sleep(Duration::from_millis(ms));
        d.on_ptt_up()
    }

    /// Returns a fixed answer (or None) and records that it was asked.
    struct FakeFormatter(Log, Option<&'static str>);
    impl Formatter for FakeFormatter {
        fn format(&mut self, text: &str) -> Option<String> {
            self.0.lock().unwrap().push(format!("format({text})"));
            self.1.map(String::from)
        }
    }

    fn with_formatter(transcript: &'static str, answer: Option<&'static str>) -> (Dictation<FakeRecorder, FakeTranscriber, FakePaster>, Log) {
        let (mut d, log) = dictation(transcript);
        d.set_formatter(Box::new(FakeFormatter(log.clone(), answer)));
        (d, log)
    }

    fn pasted(log: &Log) -> Vec<String> {
        log.lock().unwrap().iter().filter(|e| e.starts_with("paste(")).cloned().collect()
    }

    #[test]
    fn the_cleaner_runs_before_the_paste() {
        let (mut d, log) = dictation("Um, the report is done.");
        d.set_cleaner(Box::new(crate::fillers::remove));
        hold(&mut d, Some("notepad.exe"), 80).unwrap();
        assert_eq!(pasted(&log), vec!["paste(The report is done., Some(\"notepad.exe\"))"]);
    }

    #[test]
    fn terminals_get_the_transcript_without_cleaning() {
        // "cd er" is a command; removing "er" would change what runs.
        let (mut d, log) = dictation("cd er");
        d.set_cleaner(Box::new(crate::fillers::remove));
        hold(&mut d, Some("WindowsTerminal.exe"), 80).unwrap();
        assert_eq!(pasted(&log), vec!["paste(cd er, Some(\"WindowsTerminal.exe\"))"]);
        let (mut d, log) = dictation("cd er");
        d.set_cleaner(Box::new(crate::fillers::remove));
        hold(&mut d, Some("mintty.exe"), 80).unwrap();
        assert_eq!(pasted(&log), vec!["paste(cd er, Some(\"mintty.exe\"))"], "Git Bash");
    }

    #[test]
    fn a_dictation_that_was_only_fillers_pastes_nothing() {
        let (mut d, log) = dictation("Um.");
        d.set_cleaner(Box::new(crate::fillers::remove));
        assert!(hold(&mut d, Some("notepad.exe"), 80).is_none());
        assert!(pasted(&log).is_empty());
    }

    #[test]
    fn formatted_text_is_pasted_when_safe() {
        let (mut d, log) = with_formatter("Type yes to confirm.", Some("Type \"yes\" to confirm."));
        let r = hold(&mut d, Some("notepad.exe"), 80).unwrap();
        assert_eq!(pasted(&log), vec!["paste(Type \"yes\" to confirm., Some(\"notepad.exe\"))"]);
        assert_eq!(r.formatted, FormatOutcome::Applied);
    }

    #[test]
    fn result_text_is_what_was_pasted() {
        let (mut d, _) = with_formatter("Type yes to confirm.", Some("Type \"yes\" to confirm."));
        assert_eq!(hold(&mut d, Some("notepad.exe"), 80).unwrap().text, "Type \"yes\" to confirm.");
    }

    #[test]
    fn unsafe_output_falls_back_to_transcript() {
        let (mut d, log) = with_formatter("Reply with stop to unsubscribe.", Some("Stop to unsubscribe."));
        let r = hold(&mut d, Some("notepad.exe"), 80).unwrap();
        assert_eq!(pasted(&log), vec!["paste(Reply with stop to unsubscribe., Some(\"notepad.exe\"))"]);
        assert_eq!(r.formatted, FormatOutcome::Rejected);
    }

    #[test]
    fn formatter_none_pastes_transcript() {
        let (mut d, _) = with_formatter("Hello there.", None);
        let r = hold(&mut d, Some("notepad.exe"), 80).unwrap();
        assert_eq!((r.text.as_str(), r.formatted), ("Hello there.", FormatOutcome::Skipped));
    }

    #[test]
    fn unchanged_output_is_reported_as_unchanged() {
        let (mut d, _) = with_formatter("Hello there.", Some("Hello there."));
        assert_eq!(hold(&mut d, Some("notepad.exe"), 80).unwrap().formatted, FormatOutcome::Unchanged);
    }

    #[test]
    fn terminals_are_never_formatted() {
        let (mut d, log) = with_formatter("item one is ls, item two is pwd, item three is cd.", Some("1. Ls\n2. Pwd\n3. Cd"));
        let r = hold(&mut d, Some("WindowsTerminal.exe"), 80).unwrap();
        assert!(!log.lock().unwrap().iter().any(|e| e.starts_with("format(")));
        assert_eq!(r.formatted, FormatOutcome::Skipped);
    }

    #[test]
    fn long_dictations_are_not_formatted() {
        let long: &'static str = Box::leak("word ".repeat(241).into_boxed_str()); // 1205 chars
        let (mut d, log) = with_formatter(long, Some("x"));
        let r = hold(&mut d, Some("notepad.exe"), 80).unwrap();
        assert!(!log.lock().unwrap().iter().any(|e| e.starts_with("format(")));
        assert_eq!(r.formatted, FormatOutcome::Skipped);
    }

    #[test]
    fn no_formatter_is_off() {
        let (mut d, _) = dictation("Hello.");
        assert_eq!(hold(&mut d, Some("notepad.exe"), 80).unwrap().formatted, FormatOutcome::Off);
    }

    #[test]
    fn full_cycle_pastes_transcript_into_target_captured_at_key_down() {
        let (mut d, log) = dictation("Hello world.");
        let result = hold(&mut d, Some("notepad.exe"), 80).expect("a result");
        assert_eq!(result.text, "Hello world.");
        assert_eq!(result.audio_ms, 1000);
        assert!(result.pasted);
        assert_eq!(
            *log.lock().unwrap(),
            vec!["rec.start", "rec.stop", "asr", "paste(Hello world., Some(\"notepad.exe\"))"]
        );
        assert!(matches!(d.state(), State::Idle));
    }

    #[test]
    fn no_snippet_source_pastes_transcript_unchanged() {
        let (mut d, payloads) = dictation_with_payloads("My email.");
        let r = hold(&mut d, None, 80).expect("a result");
        assert_eq!(r.text, "My email.");
        assert_eq!(r.spoken, None);
        assert_eq!(*payloads.lock().unwrap(), vec![Payload::plain("My email.")]);
    }

    #[test]
    fn plain_snippet_expands_before_paste() {
        let (mut d, payloads) = dictation_with_payloads("My email.");
        d.set_snippet_source(Box::new(|| vec![snippet("my email", PLAIN_DOC)]));
        let r = hold(&mut d, None, 80).expect("a result");
        assert_eq!(r.text, "k@example.com");
        assert_eq!(r.spoken, Some("My email.".to_string()));
        assert_eq!(*payloads.lock().unwrap(), vec![Payload::plain("k@example.com")]);
    }

    #[test]
    fn formatted_snippet_pastes_html_and_plain() {
        let (mut d, payloads) = dictation_with_payloads("Sign off.");
        d.set_snippet_source(Box::new(|| vec![snippet("sign off", BOLD_DOC)]));
        let r = hold(&mut d, None, 80).expect("a result");
        assert_eq!(r.text, "Kevin");
        assert_eq!(r.spoken, Some("Sign off.".to_string()));
        let payloads = payloads.lock().unwrap();
        assert_eq!(payloads.len(), 1);
        assert_eq!(payloads[0].plain, "Kevin");
        assert!(payloads[0].html.is_some());
    }

    #[test]
    fn paste_last_keeps_a_snippets_formatting() {
        let (mut d, payloads) = dictation_with_payloads("Sign off.");
        d.set_snippet_source(Box::new(|| vec![snippet("sign off", BOLD_DOC)]));
        let r = hold(&mut d, None, 80).expect("a result");
        // Only what history keeps (the text and what was said) is used, so this works after a restart.
        let again = replay(r.spoken.as_deref(), &[snippet("sign off", BOLD_DOC)], &r.text);
        d.paste_again(&again, &tgt("notepad.exe")).unwrap();
        let payloads = payloads.lock().unwrap();
        assert_eq!(payloads.len(), 2);
        assert!(payloads[0].html.is_some());
        assert_eq!(payloads[1], payloads[0], "the same formatted paste again");
    }

    #[test]
    fn paste_last_is_plain_unless_the_snippet_still_gives_the_same_text() {
        let bold = [snippet("sign off", BOLD_DOC)];
        assert!(replay(Some("Sign off."), &bold, "Kevin").html.is_some());
        // Not a snippet dictation, even if it has the same words.
        assert_eq!(replay(None, &bold, "Kevin"), Payload::plain("Kevin"));
        // The entry's text is no longer what the snippet gives (the snippet was changed since).
        assert_eq!(replay(Some("Sign off."), &bold, "Kevin F."), Payload::plain("Kevin F."));
        // The snippet was deleted since.
        assert_eq!(replay(Some("Sign off."), &[], "Kevin"), Payload::plain("Kevin"));
        // The snippet is plain text now.
        assert_eq!(replay(Some("Sign off."), &[snippet("sign off", PLAIN_DOC)], "k@example.com"), Payload::plain("k@example.com"));
    }

    #[test]
    fn style_changes_what_was_said_but_never_a_snippets_saved_text() {
        let (mut d, payloads) = dictation_with_payloads("Send it to Sign off today.");
        d.set_styler(Box::new(|text, _| text.to_lowercase()));
        d.set_snippet_source(Box::new(|| vec![snippet("sign off", BOLD_DOC)]));
        let r = hold(&mut d, None, 80).expect("a result");
        assert_eq!(r.text, "send it to Kevin today.");
        assert_eq!(r.spoken, Some("send it to sign off today.".to_string()));
        assert_eq!(payloads.lock().unwrap()[0].plain, "send it to Kevin today.");
    }

    #[test]
    fn transcript_without_trigger_is_untouched_even_with_snippets() {
        let (mut d, payloads) = dictation_with_payloads("The weather is nice.");
        d.set_snippet_source(Box::new(|| vec![snippet("my email", PLAIN_DOC)]));
        let r = hold(&mut d, None, 80).expect("a result");
        assert_eq!(r.text, "The weather is nice.");
        assert_eq!(r.spoken, None);
        assert_eq!(*payloads.lock().unwrap(), vec![Payload::plain("The weather is nice.")]);
    }

    #[test]
    fn press_length_counts_from_the_key_down_time_not_when_it_was_handled() {
        // Key went down 600 ms ago but the event was handled late (thread busy with a Retry).
        let (mut d, _) = dictation("Hello world.");
        d.on_ptt_down_at(tgt("notepad.exe"), Instant::now() - Duration::from_millis(600));
        let r = d.on_ptt_up();
        assert!(r.is_some(), "a real press must not be discarded as accidental");
    }

    #[test]
    fn short_press_is_discarded() {
        let (mut d, log) = dictation("Hello world.");
        assert!(hold(&mut d, Some("notepad.exe"), 5).is_none());
        assert_eq!(*log.lock().unwrap(), vec!["rec.start", "rec.cancel"]);
        assert!(matches!(d.state(), State::Idle));
    }

    #[test]
    fn empty_or_whitespace_transcript_does_not_paste() {
        let (mut d, log) = dictation("   ");
        assert!(hold(&mut d, Some("notepad.exe"), 80).is_none());
        assert!(!log.lock().unwrap().iter().any(|l| l.starts_with("paste")));
        assert!(matches!(d.state(), State::Idle));
    }

    #[test]
    fn abort_while_recording_cancels_and_returns_to_idle() {
        let (mut d, log) = dictation("Hello world.");
        d.on_ptt_down(Target::default());
        d.on_abort();
        assert_eq!(*log.lock().unwrap(), vec!["rec.start", "rec.cancel"]);
        assert!(matches!(d.state(), State::Idle));
        assert!(d.on_ptt_up().is_none());
    }

    #[test]
    fn second_key_down_while_recording_is_ignored() {
        let (mut d, log) = dictation("Hello world.");
        d.on_ptt_down(tgt("a.exe"));
        d.on_ptt_down(tgt("b.exe"));
        std::thread::sleep(Duration::from_millis(80));
        d.on_ptt_up();
        let log = log.lock().unwrap();
        assert_eq!(log.iter().filter(|l| *l == "rec.start").count(), 1);
        assert!(log.last().unwrap().contains("a.exe"));
    }

    #[test]
    fn state_listener_sees_recording_transcribing_idle() {
        let (mut d, _) = dictation("Hello world.");
        let seen: Arc<Mutex<Vec<&'static str>>> = Default::default();
        let s = seen.clone();
        d.set_state_listener(Box::new(move |name| s.lock().unwrap().push(name)));
        hold(&mut d, None, 80);
        assert_eq!(*seen.lock().unwrap(), vec!["recording", "transcribing", "idle"]);
    }

    #[test]
    fn transcript_left_on_clipboard_is_still_a_result_marked_not_pasted() {
        let log: Log = Default::default();
        let mut d = Dictation::new(
            FakeRecorder(log.clone()),
            FakeTranscriber(log.clone(), "Hello world."),
            FakePaster(log.clone(), PasteOutcome::LeftOnClipboard, Default::default()),
            MIN_PRESS,
        );
        let r = hold(&mut d, Some("notepad.exe"), 80).expect("a result");
        assert_eq!(r.text, "Hello world.");
        assert!(!r.pasted);
    }

    #[test]
    fn recording_past_max_length_is_cancelled_on_tick() {
        let (mut d, log) = dictation("Hello world.");
        d.set_max_recording(Duration::from_millis(30));
        d.on_ptt_down(tgt("notepad.exe"));
        d.on_tick();
        assert!(matches!(d.state(), State::Recording { .. }));
        std::thread::sleep(Duration::from_millis(50));
        d.on_tick();
        assert!(matches!(d.state(), State::Idle));
        assert_eq!(log.lock().unwrap().last().unwrap(), "rec.cancel");
        assert!(d.on_ptt_up().is_none());
    }

    struct VocabTranscriber(Arc<Mutex<Vec<Vec<String>>>>);
    impl Transcriber for VocabTranscriber {
        fn transcribe(&mut self, _: &[f32], vocabulary: &[String]) -> anyhow::Result<String> {
            self.0.lock().unwrap().push(vocabulary.to_vec());
            Ok("Hello.".into())
        }
        fn transcribe_words(&mut self, _: &[f32], _: &[String]) -> anyhow::Result<Vec<crate::asr::Word>> {
            unreachable!("a short dictation is transcribed in one pass")
        }
    }

    #[test]
    fn vocabulary_is_read_at_each_release_and_passed_to_transcriber() {
        let log: Log = Default::default();
        let seen: Arc<Mutex<Vec<Vec<String>>>> = Default::default();
        let mut d = Dictation::new(
            FakeRecorder(log.clone()),
            VocabTranscriber(seen.clone()),
            FakePaster(log.clone(), PasteOutcome::Pasted, Default::default()),
            MIN_PRESS,
        );
        let mut calls = 0;
        d.set_vocabulary_source(Box::new(move || {
            calls += 1;
            if calls == 1 { vec!["Medusa".into()] } else { vec!["Medusa".into(), "Tauri".into()] }
        }));
        hold(&mut d, None, 80);
        hold(&mut d, None, 80);
        assert_eq!(*seen.lock().unwrap(), vec![vec!["Medusa".to_string()], vec!["Medusa".to_string(), "Tauri".to_string()]]);
    }

    #[test]
    fn result_carries_samples_and_app() {
        let (mut d, _) = dictation("Hello world.");
        let r = hold(&mut d, Some("notepad.exe"), 80).expect("a result");
        assert_eq!(r.samples.len(), 16_000);
        assert_eq!(r.app.as_deref(), Some("notepad.exe"));
    }

    #[test]
    fn retranscribe_when_idle_uses_given_vocabulary_and_does_not_paste() {
        let log: Log = Default::default();
        let seen: Arc<Mutex<Vec<Vec<String>>>> = Default::default();
        let mut d = Dictation::new(FakeRecorder(log.clone()), VocabTranscriber(seen.clone()), FakePaster(log.clone(), PasteOutcome::Pasted, Default::default()), MIN_PRESS);
        let text = d.retranscribe(&[0.0; 160], &["Medusa".to_string()]).unwrap();
        assert_eq!(text, "Hello.");
        assert_eq!(*seen.lock().unwrap(), vec![vec!["Medusa".to_string()]]);
        assert!(log.lock().unwrap().is_empty(), "no recording, no paste");
        assert!(matches!(d.state(), State::Idle));
    }

    #[test]
    fn paste_text_pastes_when_idle_and_refuses_while_recording() {
        let (mut d, log) = dictation("Hello world.");
        assert_eq!(d.paste_again(&Payload::plain("Last one."), &tgt("notepad.exe")).unwrap(), PasteOutcome::Pasted);
        assert_eq!(log.lock().unwrap().last().unwrap(), "paste(Last one., Some(\"notepad.exe\"))");
        d.on_ptt_down(tgt("notepad.exe"));
        assert!(d.paste_again(&Payload::plain("Last one."), &tgt("notepad.exe")).is_err());
    }

    #[test]
    fn retranscribe_refuses_while_recording() {
        let (mut d, log) = dictation("Hello world.");
        d.on_ptt_down(tgt("notepad.exe"));
        let err = d.retranscribe(&[0.0; 160], &[]).unwrap_err();
        assert!(err.to_string().contains("Finish dictating first"), "{err}");
        std::thread::sleep(Duration::from_millis(80));
        let r = d.on_ptt_up().expect("dictation still completes");
        assert!(r.pasted);
        assert_eq!(log.lock().unwrap().iter().filter(|l| *l == "asr").count(), 1);
    }

    #[test]
    fn styler_reshapes_the_text_for_the_target_before_pasting() {
        let (mut d, log) = dictation("Hello world.");
        d.set_styler(Box::new(|text, target| format!("{} [{}]", text.trim_end_matches('.'), target.process_name.as_deref().unwrap_or("?"))));
        let r = hold(&mut d, Some("slack.exe"), 80).expect("a result");
        assert_eq!(r.text, "Hello world [slack.exe]", "history records what was pasted");
        assert_eq!(log.lock().unwrap().last().unwrap(), "paste(Hello world [slack.exe], Some(\"slack.exe\"))");
    }

    #[test]
    fn styler_runs_on_the_formatted_text() {
        let (mut d, log) = with_formatter("Type yes to confirm.", Some("Type \"yes\" to confirm."));
        d.set_styler(Box::new(|text, _| text.trim_end_matches('.').to_string()));
        let r = hold(&mut d, Some("notepad.exe"), 80).unwrap();
        assert_eq!(r.text, "Type \"yes\" to confirm");
        assert_eq!(r.formatted, FormatOutcome::Applied);
        assert_eq!(pasted(&log), vec!["paste(Type \"yes\" to confirm, Some(\"notepad.exe\"))"]);
    }

    #[test]
    fn terminals_are_never_styled() {
        let (mut d, _) = dictation("git status.");
        d.set_styler(Box::new(|text, _| text.replace('.', "!")));
        assert_eq!(hold(&mut d, Some("WindowsTerminal.exe"), 80).unwrap().text, "git status.");
    }

    #[test]
    fn no_vocabulary_source_means_empty_vocabulary() {
        let log: Log = Default::default();
        let seen: Arc<Mutex<Vec<Vec<String>>>> = Default::default();
        let mut d = Dictation::new(FakeRecorder(log.clone()), VocabTranscriber(seen.clone()), FakePaster(log, PasteOutcome::Pasted, Default::default()), MIN_PRESS);
        hold(&mut d, None, 80);
        assert_eq!(*seen.lock().unwrap(), vec![Vec::<String>::new()]);
    }

    /// Hands its recording over a second at a time while recording, as the microphone does.
    struct LiveRecorder {
        audio: Vec<f32>,
        given: usize,
        /// The microphone fails when the recording is stopped.
        fail_stop: bool,
    }
    impl Recorder for LiveRecorder {
        fn start(&mut self) -> anyhow::Result<()> {
            self.given = 0;
            Ok(())
        }
        fn drain(&mut self) -> Vec<f32> {
            let from = self.given;
            self.given = (from + 16_000).min(self.audio.len());
            self.audio[from..self.given].to_vec()
        }
        fn stop(&mut self) -> anyhow::Result<Vec<f32>> {
            if self.fail_stop {
                anyhow::bail!("microphone unplugged");
            }
            let from = std::mem::replace(&mut self.given, self.audio.len());
            Ok(self.audio[from..].to_vec())
        }
        fn cancel(&mut self) {}
    }

    use super::pieces::fake::{one_pass, speech, ToneModel};

    fn live(audio: &[f32]) -> Dictation<LiveRecorder, ToneModel, FakePaster> {
        let paster = FakePaster(Default::default(), PasteOutcome::Pasted, Default::default());
        Dictation::new(LiveRecorder { audio: audio.to_vec(), given: 0, fail_stop: false }, ToneModel::default(), paster, MIN_PRESS)
    }

    /// Holds the key for `seconds` of the recording (a tick each second), then releases it.
    fn hold_live(d: &mut Dictation<LiveRecorder, ToneModel, FakePaster>, seconds: usize) -> Option<DictationResult> {
        d.on_ptt_down_at(tgt("notepad.exe"), Instant::now() - Duration::from_secs(1));
        for _ in 0..seconds {
            d.on_tick();
        }
        d.on_ptt_up()
    }

    #[test]
    fn a_long_dictation_is_transcribed_while_the_key_is_held() {
        let audio = speech(120, 4); // 72 s
        let mut d = live(&audio);
        d.on_ptt_down_at(tgt("notepad.exe"), Instant::now() - Duration::from_secs(1));
        for _ in 0..72 {
            d.on_tick();
        }
        let before_release = d.transcriber.calls.len();
        assert!(before_release >= 3, "{before_release} pieces done before release");
        let r = d.on_ptt_up().expect("a result");
        assert_eq!(d.transcriber.calls.len(), before_release + 1, "only the end is left at release");
        let last = d.transcriber.calls.last().unwrap().0;
        assert!(last <= 25 * 16_000, "the end is short however long the dictation: {last} samples");
        assert_eq!(r.text, one_pass(&audio), "the same text as transcribing it all at once");
        assert_eq!(r.samples, audio, "history gets the whole recording");
        assert_eq!(r.audio_ms, audio.len() as u64 * 1000 / 16_000);
    }

    #[test]
    fn a_long_dictation_reads_the_dictionary_once() {
        let audio = speech(120, 4);
        let mut d = live(&audio);
        let reads: Arc<Mutex<u32>> = Default::default();
        let r = reads.clone();
        d.set_vocabulary_source(Box::new(move || {
            *r.lock().unwrap() += 1;
            vec!["Medusa".into()]
        }));
        hold_live(&mut d, 72).unwrap();
        assert_eq!(*reads.lock().unwrap(), 1);
        let given = &d.transcriber.vocabularies;
        assert!(given.len() >= 4 && given.iter().all(|v| v == &["Medusa".to_string()]), "every piece gets the dictionary: {given:?}");
    }

    #[test]
    fn an_aborted_long_dictation_leaves_nothing_for_the_next_one() {
        let long = speech(120, 4);
        let mut d = live(&long);
        d.on_ptt_down_at(tgt("notepad.exe"), Instant::now() - Duration::from_secs(1));
        for _ in 0..40 {
            d.on_tick();
        }
        d.on_abort();
        assert!(matches!(d.state(), State::Idle));

        let short = speech(10, 0);
        d.recorder.audio = short.clone();
        let r = hold_live(&mut d, 2).expect("a result");
        assert_eq!(r.text, one_pass(&short));
        assert_eq!(r.samples, short);
    }

    #[test]
    fn a_piece_that_fails_while_recording_does_not_lose_the_dictation() {
        let audio = speech(120, 4);
        let mut d = live(&audio);
        d.transcriber.fail_after = Some(0);
        let r = hold_live(&mut d, 72).expect("a result");
        assert_eq!(r.text, one_pass(&audio));
    }

    #[test]
    fn a_later_piece_failing_while_recording_keeps_the_dictation_and_the_next_one_works_as_usual() {
        let audio = speech(120, 4);
        let mut d = live(&audio);
        d.transcriber.fail_after = Some(2);
        let r = hold_live(&mut d, 72).expect("a result");
        assert_eq!(r.text, one_pass(&audio), "the pieces before the failure are kept, the rest is done at release");

        // The failure doesn't carry over: the next long dictation is transcribed while recording again.
        d.transcriber.calls.clear();
        d.on_ptt_down_at(tgt("notepad.exe"), Instant::now() - Duration::from_secs(1));
        for _ in 0..72 {
            d.on_tick();
        }
        assert!(d.transcriber.calls.len() >= 3, "{} pieces before release", d.transcriber.calls.len());
        assert_eq!(d.on_ptt_up().expect("a result").text, one_pass(&audio));
    }

    /// A short dictation right after `d`'s long one ended badly: it must get only its own audio and words.
    fn next_dictation_is_clean(d: &mut Dictation<LiveRecorder, ToneModel, FakePaster>) {
        let short = speech(10, 0);
        d.recorder.audio = short.clone();
        d.recorder.fail_stop = false;
        let r = hold_live(d, 2).expect("a result");
        assert_eq!(r.text, one_pass(&short));
        assert_eq!(r.samples, short);
    }

    #[test]
    fn a_long_dictation_lost_when_the_microphone_fails_at_release_leaves_nothing_behind() {
        let mut d = live(&speech(120, 4));
        d.recorder.fail_stop = true;
        assert!(hold_live(&mut d, 72).is_none());
        assert!(matches!(d.state(), State::Idle));
        next_dictation_is_clean(&mut d);
    }

    #[test]
    fn a_long_dictation_cancelled_for_running_too_long_leaves_nothing_behind() {
        let mut d = live(&speech(120, 4));
        d.on_ptt_down_at(tgt("notepad.exe"), Instant::now() - Duration::from_secs(1));
        for _ in 0..40 {
            d.on_tick();
        }
        assert!(!d.transcriber.calls.is_empty(), "pieces were transcribed before the limit");
        d.set_max_recording(Duration::from_millis(1));
        d.on_tick();
        assert!(matches!(d.state(), State::Idle));
        d.set_max_recording(MAX_RECORDING);
        next_dictation_is_clean(&mut d);
    }

    #[test]
    fn nothing_is_transcribed_early_for_a_short_dictation() {
        let audio = speech(20, 4); // about 12 s
        let mut d = live(&audio);
        let r = hold_live(&mut d, 10).expect("a result");
        assert_eq!(d.transcriber.calls, vec![(audio.len(), false)], "one pass at release, as before");
        assert_eq!(r.text, one_pass(&audio));
    }
}
