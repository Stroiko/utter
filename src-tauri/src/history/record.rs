//! Recording a finished dictation into history (and its audio, when the user turned that on).

use std::path::Path;

use crate::audio::wav;
use crate::store::{HistoryEntry, NewDictation, Store};

/// A dictation that just finished, as the pipeline reports it.
pub struct Finished<'a> {
    pub text: &'a str,
    pub app: Option<&'a str>,
    pub audio_ms: u64,
    pub asr_ms: u64,
    pub pasted: bool,
    /// The transcript before snippets expanded, when one fired (then `text` is the pasted result).
    pub spoken: Option<&'a str>,
    /// 16 kHz mono.
    pub samples: &'a [f32],
}

/// The audio file name for a dictation. Always derived from the id, never from user input.
pub(crate) fn audio_file_name(id: i64) -> String {
    format!("{id}.wav")
}

/// Adds the dictation to history. When audio saving is on, also writes `<id>.wav` into
/// `audio_dir`; if that fails, the error is logged and the row is kept without audio.
pub fn record(store: &Store, audio_dir: &Path, f: &Finished, now: i64) -> anyhow::Result<HistoryEntry> {
    let id = store.add_dictation(&NewDictation { created_at: now, text: f.text, app: f.app, audio_ms: f.audio_ms, asr_ms: f.asr_ms, pasted: f.pasted, spoken: f.spoken })?;
    if store.save_audio()? {
        let name = audio_file_name(id);
        let written = std::fs::create_dir_all(audio_dir).map_err(anyhow::Error::from).and_then(|_| wav::write_16k_mono(&audio_dir.join(&name), f.samples));
        match written {
            Ok(()) => store.set_audio_file(id, Some(&name))?,
            Err(e) => log::error!("history: could not save audio for #{id}: {e:#}"),
        }
    }
    store.dictation(id)?.ok_or_else(|| anyhow::anyhow!("dictation #{id} vanished"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A fresh temp audio dir for one test; removed when dropped.
    pub(crate) struct TempDir(pub PathBuf);
    impl TempDir {
        pub(crate) fn new(name: &str) -> Self {
            let p = std::env::temp_dir().join(format!("utter-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn finished(samples: &[f32]) -> Finished<'_> {
        Finished { text: "Ship the Medusa build.", app: Some("slack.exe"), audio_ms: 1000, asr_ms: 40, pasted: true, spoken: None, samples }
    }

    #[test]
    fn record_without_save_audio_writes_no_file() {
        let dir = TempDir::new("rec-off");
        let s = Store::open_in_memory().unwrap();
        let e = record(&s, &dir.0, &finished(&[0.1; 16_000]), 100).unwrap();
        assert_eq!(e.text, "Ship the Medusa build.");
        assert_eq!(e.words, 4);
        assert_eq!(e.app.as_deref(), Some("slack.exe"));
        assert!(!e.has_audio);
        assert!(!dir.0.exists());
    }

    #[test]
    fn record_with_save_audio_writes_id_wav_and_sets_has_audio() {
        let dir = TempDir::new("rec-on");
        let s = Store::open_in_memory().unwrap();
        s.set_save_audio(true).unwrap();
        let e = record(&s, &dir.0, &finished(&[0.1; 16_000]), 100).unwrap();
        assert!(e.has_audio);
        let path = dir.0.join(format!("{}.wav", e.id));
        assert_eq!(crate::audio::wav::read_16k_mono(&path).unwrap().len(), 16_000);
        assert_eq!(s.audio_file(e.id).unwrap(), Some(format!("{}.wav", e.id)));
    }

    #[test]
    fn record_keeps_the_row_when_the_audio_write_fails() {
        let dir = TempDir::new("rec-fail");
        // A file where the audio directory should be makes create_dir_all fail.
        std::fs::create_dir_all(dir.0.parent().unwrap()).unwrap();
        std::fs::write(&dir.0, b"not a dir").unwrap();
        let s = Store::open_in_memory().unwrap();
        s.set_save_audio(true).unwrap();
        let e = record(&s, &dir.0, &finished(&[0.1; 160]), 100).unwrap();
        assert!(!e.has_audio);
        assert_eq!(s.history(None, 10).unwrap().len(), 1);
        std::fs::remove_file(&dir.0).unwrap();
    }

    #[test]
    fn record_passes_spoken_through() {
        let dir = TempDir::new("rec-spoken");
        let s = Store::open_in_memory().unwrap();
        let f = Finished { spoken: Some("My email."), text: "me@example.com is my address, write any time.", ..finished(&[0.1; 160]) };
        let e = record(&s, &dir.0, &f, 100).unwrap();
        assert!(e.snippet);
        assert_eq!(e.words, 2);
        assert_eq!(e.text, "me@example.com is my address, write any time.");
    }
}
