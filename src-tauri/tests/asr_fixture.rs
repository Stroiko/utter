// Needs the speech model and the clips from scripts/make-fixtures.ps1; run with `cargo test -- --ignored`.
use std::path::Path;
use utter_lib::asr::{default_model_dir, Device, ParakeetTranscriber, Transcriber};
use utter_lib::eval::word_edits;
use utter_lib::pipeline::pieces::Pieces;

fn read_wav_16k_mono(path: &str) -> Vec<f32> {
    let mut r = hound::WavReader::open(path).expect("fixture wav");
    assert_eq!(r.spec().sample_rate, 16_000);
    assert_eq!(r.spec().channels, 1);
    r.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect()
}

fn load() -> ParakeetTranscriber {
    ParakeetTranscriber::load(&default_model_dir(), Device::Cpu).unwrap()
}

fn names_vocab() -> Vec<String> {
    ["Kubernetes", "Tauri", "Siobhan", "Medusa"].map(String::from).to_vec()
}

#[test]
#[ignore = "needs downloaded model; run with --ignored"]
fn parakeet_transcribes_fixture() {
    let samples = read_wav_16k_mono("tests/fixtures/sample-en.wav");
    let text = load().transcribe(&samples, &[]).unwrap().to_lowercase();
    for w in ["utter", "voice", "text", "windows", "offline"] {
        assert!(text.contains(w), "{text}");
    }
    assert!(text.ends_with('.'), "{text}");
}

#[test]
#[ignore = "needs downloaded model; run with --ignored"]
fn vocabulary_fixes_names() {
    let samples = read_wav_16k_mono("tests/fixtures/names-en.wav");
    let text = load().transcribe(&samples, &names_vocab()).unwrap();
    let hits = names_vocab().iter().filter(|w| text.contains(w.as_str())).count();
    assert!(hits >= 3, "only {hits}/4 names in: {text}");
}

#[test]
#[ignore = "needs downloaded model; run with --ignored"]
fn vocabulary_leaves_plain_speech_alone() {
    let samples = read_wav_16k_mono("tests/fixtures/sample-en.wav");
    let text = load().transcribe(&samples, &names_vocab()).unwrap();
    assert_eq!(text, "Utter turns my voice into text on Windows, and it runs completely offline.");
}

#[test]
fn default_model_dir_is_under_localappdata_utter() {
    let dir = default_model_dir();
    assert!(dir.ends_with(Path::new("Utter").join("models").join("parakeet-tdt-0.6b-v2-gguf")), "{}", dir.display());
    assert!(dir.starts_with(std::env::var("LOCALAPPDATA").unwrap()), "{}", dir.display());
}

#[test]
#[ignore = "needs downloaded model; run with --ignored"]
fn mixed_case_and_digit_words_leave_plain_speech_alone() {
    let samples = read_wav_16k_mono("tests/fixtures/sample-en.wav");
    let vocab: Vec<String> = ["iPhone", "GPT4", "café☕"].map(String::from).to_vec();
    let text = load().transcribe(&samples, &vocab).unwrap();
    assert_eq!(text, "Utter turns my voice into text on Windows, and it runs completely offline.");
}

/// Known limitation of transcribe.cpp 0.6.0's boosting (no strength setting exposed): a dictionary
/// word that shares its first piece with a spoken word can bend that word. "Udemy" turns the
/// fixture's "Utter" into "Udder". This pins today's behaviour so an engine upgrade that fixes it
/// shows up as a failing test (then flip the assertion).
#[test]
#[ignore = "needs downloaded model; run with --ignored"]
fn known_over_boost_similar_word_prefix_bends_a_spoken_word() {
    let samples = read_wav_16k_mono("tests/fixtures/sample-en.wav");
    let text = load().transcribe(&samples, &["Udemy".to_string()]).unwrap();
    assert!(text.starts_with("Udder"), "engine behaviour changed: {text}");
}

/// A long dictation is transcribed in pieces while it is being recorded (`pipeline::pieces`).
/// With the real model that has to read like the whole recording transcribed in one pass:
/// the same words, and no capitals or full stops where the pieces meet.
#[test]
#[ignore = "needs downloaded model; run with --ignored"]
fn a_long_dictation_in_pieces_reads_like_one_pass() {
    let samples = read_wav_16k_mono("tests/fixtures/long-en.wav");
    let mut model = load();
    let one_pass = model.transcribe(&samples, &[]).unwrap();

    // As the app does it: a second of audio at a time, a piece whenever one is ready.
    let mut pieces = Pieces::default();
    for second in samples.chunks(16_000) {
        pieces.push(second);
        pieces.advance(&mut model, &[]).unwrap();
    }
    let done = pieces.finish(&mut model, &[]).unwrap();
    assert!(done.pieces >= 5, "{} pieces for {} s", done.pieces, samples.len() / 16_000);

    let words = |text: &str| text.split_whitespace().map(String::from).collect::<Vec<_>>();
    let (whole, in_pieces) = (words(&one_pass), words(&done.text));
    let differ = word_edits(&whole, &in_pieces);
    assert!(differ <= 3, "{differ} of {} words differ (punctuation and capitals count):\n{one_pass}\n\n{}", whole.len(), done.text);
}
