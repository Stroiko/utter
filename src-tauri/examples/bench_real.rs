//! Real-voice accuracy: re-transcribes the clips you marked "Use for testing" in Home, with an empty
//! dictionary and with your current one, and compares each to the text you typed.
//! Local only. Prints ids and numbers; transcripts only with --show-text.
//!
//! Run: cargo run --release --example bench_real [-- --show-text]
//! Uses UTTER_DATA_DIR if set (e.g. a demo profile), else %LOCALAPPDATA%\Utter.

use utter_lib::asr::{default_model_dir, Device, ParakeetTranscriber, Transcriber};
use utter_lib::audio::wav;
use utter_lib::eval::word_errors;
use utter_lib::store::{audio_dir, default_db_path, Store};

fn pct(edits: usize, words: usize) -> String {
    if words == 0 {
        return "n/a".into();
    }
    format!("{:.1}%", (1.0 - edits as f64 / words as f64).max(0.0) * 100.0)
}

fn main() -> anyhow::Result<()> {
    let show_text = std::env::args().any(|a| a == "--show-text");
    let store = Store::open_read_only(&default_db_path())?;
    let clips = store.testing_clips()?;
    if clips.is_empty() {
        println!("No clips marked for testing yet.");
        return Ok(());
    }
    let dictionary: Vec<String> = store.words()?.into_iter().map(|w| w.word).collect();
    println!("{} clip(s), dictionary of {} word(s)", clips.len(), dictionary.len());

    let mut t = ParakeetTranscriber::load(&default_model_dir(), Device::Cpu)?;
    let dir = audio_dir();
    let (mut total_words, mut edits_plain, mut edits_dict) = (0, 0, 0);
    for (id, file, reference) in clips {
        let samples = match wav::read_16k_mono(&dir.join(&file)) {
            Ok(s) => s,
            Err(e) => {
                println!("#{id}  skipped: {e:#}");
                continue;
            }
        };
        let plain = t.transcribe(&samples, &[])?;
        let with_dict = t.transcribe(&samples, &dictionary)?;
        let (ep, words) = word_errors(&reference, &plain);
        let (ed, _) = word_errors(&reference, &with_dict);
        total_words += words;
        edits_plain += ep;
        edits_dict += ed;
        println!("#{id}  audio {:.1} s  no-dict {ep}/{words} errors  dict {ed}/{words} errors", samples.len() as f64 / 16_000.0);
        if show_text {
            println!("    said:    {reference}\n    no-dict: {plain}\n    dict:    {with_dict}");
        }
    }
    println!("word accuracy: no dictionary {}  |  with dictionary {}", pct(edits_plain, total_words), pct(edits_dict, total_words));
    Ok(())
}
