//! Runs the correction audio check on a WAV of TEST speech (e.g. Windows text-to-speech): prints
//! the plain transcript, the transcript with `word` boosted, and whether `from` -> `word` passes.
//! For synthetic test sentences only; it prints transcripts.
//!
//! Run: cargo run --release --example check_probe -- <file.wav> <from> <word>

use utter_lib::asr::{default_model_dir, Device, ParakeetTranscriber, Transcriber};
use utter_lib::audio::wav;
use utter_lib::corrections::watcher::verified;
use utter_lib::corrections::Correction;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, from, word] = args.as_slice() else { anyhow::bail!("usage: check_probe <file.wav> <from> <word>") };
    let samples = wav::read_16k_mono(std::path::Path::new(path))?;
    let mut t = ParakeetTranscriber::load(&default_model_dir(), Device::Cpu)?;
    let plain = t.transcribe(&samples, &[])?;
    let boosted = t.transcribe(&samples, std::slice::from_ref(word))?;
    let c = Correction { from: from.clone(), to: word.clone() };
    println!("plain:   {plain}\nboosted: {boosted}\nverified: {}", verified(&c, &plain, &boosted));
    Ok(())
}
