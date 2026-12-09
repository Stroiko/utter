//! Transcribes many 16 kHz mono WAV files with Parakeet, exactly as Utter does before formatting
//! (cleanup-model training, `training/tts_asr.py`). Reads one WAV path per line on stdin and prints
//! one JSON line per file: {"wav": "...", "text": "..."}.
//! Run: cargo run --release --example transcribe_batch < list.txt > out.jsonl

use std::io::{BufRead, Write};

use utter_lib::asr::{default_model_dir, Device, ParakeetTranscriber, Transcriber};

fn main() -> anyhow::Result<()> {
    let mut t = ParakeetTranscriber::load(&default_model_dir(), Device::Cpu)?;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in std::io::stdin().lock().lines() {
        let path = line?;
        let path = path.trim();
        if path.is_empty() {
            continue;
        }
        let text = match hound::WavReader::open(path) {
            Ok(mut r) => {
                let samples: Vec<f32> = r.samples::<i16>().filter_map(Result::ok).map(|s| s as f32 / 32768.0).collect();
                t.transcribe(&samples, &[]).unwrap_or_default()
            }
            Err(_) => String::new(),
        };
        writeln!(out, "{}", serde_json::json!({ "wav": path, "text": text.trim() }))?;
        out.flush()?;
    }
    Ok(())
}
