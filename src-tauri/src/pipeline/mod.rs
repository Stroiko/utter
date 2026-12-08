//! The dictation state machine: key down → record → key up → transcribe → paste.
//! Pure logic over the `Recorder`, `Transcriber` and `Paster` traits, so it's tested with fakes.

use std::time::{Duration, Instant};

use crate::asr::Transcriber;
use crate::audio::Recorder;
use crate::paste::Paster;

/// Presses shorter than this are treated as accidental and discarded.
pub const MIN_PRESS: Duration = Duration::from_millis(500);

#[derive(Debug)]
pub enum State {
    Idle,
    /// `target` is the foreground app at key-down; the paste goes there.
    Recording { started: Instant, target: Option<String> },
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
    pub text: String,
    /// Length of the recorded audio.
    pub audio_ms: u64,
    /// Time spent in speech recognition.
    pub asr_ms: u64,
    /// Key release → paste sent.
    pub total_ms: u64,
}

pub type StateListener = Box<dyn FnMut(&'static str) + Send>;

pub struct Dictation<R: Recorder, T: Transcriber, P: Paster> {
    recorder: R,
    transcriber: T,
    paster: P,
    min_press: Duration,
    state: State,
    listener: Option<StateListener>,
}

impl<R: Recorder, T: Transcriber, P: Paster> Dictation<R, T, P> {
    pub fn new(recorder: R, transcriber: T, paster: P, min_press: Duration) -> Self {
        Self { recorder, transcriber, paster, min_press, state: State::Idle, listener: None }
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

    pub fn on_ptt_down(&mut self, target: Option<String>) {
        if !matches!(self.state, State::Idle) {
            return;
        }
        if let Err(e) = self.recorder.start() {
            log::error!("could not start recording: {e:#}");
            return;
        }
        self.set_state(State::Recording { started: Instant::now(), target });
    }

    pub fn on_abort(&mut self) {
        if matches!(self.state, State::Recording { .. }) {
            self.recorder.cancel();
            self.set_state(State::Idle);
        }
    }

    pub fn on_ptt_up(&mut self) -> Option<DictationResult> {
        let State::Recording { started, target } = std::mem::replace(&mut self.state, State::Idle) else {
            return None;
        };
        if started.elapsed() < self.min_press {
            self.recorder.cancel();
            self.set_state(State::Idle);
            return None;
        }
        let released = Instant::now();
        self.set_state(State::Transcribing);
        let result = self.finish(released, target.as_deref());
        self.set_state(State::Idle);
        result
    }

    fn finish(&mut self, released: Instant, target: Option<&str>) -> Option<DictationResult> {
        let samples = self.recorder.stop().map_err(|e| log::error!("stop recording: {e:#}")).ok()?;
        let audio_ms = samples.len() as u64 * 1000 / 16_000;
        let asr_start = Instant::now();
        let text = self.transcriber.transcribe(&samples).map_err(|e| log::error!("transcribe: {e:#}")).ok()?;
        let asr_ms = asr_start.elapsed().as_millis() as u64;
        let text = text.trim().to_string();
        if text.is_empty() {
            log::info!("empty transcript ({audio_ms} ms of audio); nothing pasted");
            return None;
        }
        self.paster.paste(&text, target).map_err(|e| log::error!("paste: {e:#}")).ok()?;
        Some(DictationResult { text, audio_ms, asr_ms, total_ms: released.elapsed().as_millis() as u64 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asr::Transcriber;
    use crate::audio::Recorder;
    use crate::paste::Paster;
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
        fn transcribe(&mut self, _: &[f32]) -> anyhow::Result<String> {
            self.0.lock().unwrap().push("asr".into());
            Ok(self.1.to_string())
        }
    }

    struct FakePaster(Log);
    impl Paster for FakePaster {
        fn paste(&mut self, text: &str, target: Option<&str>) -> anyhow::Result<()> {
            self.0.lock().unwrap().push(format!("paste({text}, {target:?})"));
            Ok(())
        }
    }

    const MIN_PRESS: Duration = Duration::from_millis(50);

    fn dictation(transcript: &'static str) -> (Dictation<FakeRecorder, FakeTranscriber, FakePaster>, Log) {
        let log: Log = Default::default();
        let d = Dictation::new(
            FakeRecorder(log.clone()),
            FakeTranscriber(log.clone(), transcript),
            FakePaster(log.clone()),
            MIN_PRESS,
        );
        (d, log)
    }

    fn hold(d: &mut Dictation<FakeRecorder, FakeTranscriber, FakePaster>, target: Option<&str>, ms: u64) -> Option<DictationResult> {
        d.on_ptt_down(target.map(String::from));
        std::thread::sleep(Duration::from_millis(ms));
        d.on_ptt_up()
    }

    #[test]
    fn full_cycle_pastes_transcript_into_target_captured_at_key_down() {
        let (mut d, log) = dictation("Hello world.");
        let result = hold(&mut d, Some("notepad.exe"), 80).expect("a result");
        assert_eq!(result.text, "Hello world.");
        assert_eq!(result.audio_ms, 1000);
        assert_eq!(
            *log.lock().unwrap(),
            vec!["rec.start", "rec.stop", "asr", "paste(Hello world., Some(\"notepad.exe\"))"]
        );
        assert!(matches!(d.state(), State::Idle));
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
        d.on_ptt_down(None);
        d.on_abort();
        assert_eq!(*log.lock().unwrap(), vec!["rec.start", "rec.cancel"]);
        assert!(matches!(d.state(), State::Idle));
        assert!(d.on_ptt_up().is_none());
    }

    #[test]
    fn second_key_down_while_recording_is_ignored() {
        let (mut d, log) = dictation("Hello world.");
        d.on_ptt_down(Some("a.exe".into()));
        d.on_ptt_down(Some("b.exe".into()));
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
}
