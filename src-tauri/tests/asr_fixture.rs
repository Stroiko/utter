use std::path::Path;
use utter_lib::asr::{default_model_dir, Device, ParakeetTranscriber, Transcriber};

fn read_wav_16k_mono(path: &str) -> Vec<f32> {
    transcribe_rs::audio::read_wav_samples(Path::new(path)).expect("fixture wav")
}

#[test]
#[ignore = "needs downloaded model; run with --ignored"]
fn parakeet_transcribes_fixture() {
    let samples = read_wav_16k_mono("tests/fixtures/sample-en.wav");
    let mut t = ParakeetTranscriber::load(&default_model_dir(), Device::Cpu).unwrap();
    let text = t.transcribe(&samples).unwrap().to_lowercase();
    for w in ["utter", "voice", "text", "windows", "offline"] {
        assert!(text.contains(w), "{text}");
    }
    assert!(text.ends_with('.'), "{text}");
}

#[test]
fn default_model_dir_is_under_localappdata_utter() {
    let dir = default_model_dir();
    assert!(dir.ends_with(Path::new("Utter").join("models").join("parakeet-tdt-0.6b-v2-int8")), "{}", dir.display());
    assert!(dir.starts_with(std::env::var("LOCALAPPDATA").unwrap()), "{}", dir.display());
}
