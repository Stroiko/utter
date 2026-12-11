//! Long dictations: how the wait after key release grows when the whole recording is transcribed
//! in one pass, and what it is when the recording is transcribed in pieces while it is being made
//! (what the app does, see `pipeline::pieces`).
//!
//!   cargo run --release --example bench_long -- path/to/long-16k-mono.wav [--quick] [--text]
//!
//! If a .txt with the words that were spoken sits next to the .wav, both transcripts are scored
//! against it. `--quick` times one pass on the whole clip only, not on shorter stretches of it.
//! `--text` prints the transcripts.

use std::time::Instant;

use utter_lib::asr::{default_model_dir, Device, ParakeetTranscriber, Transcriber};
use utter_lib::eval::{word_edits, word_errors};
use utter_lib::pipeline::pieces::Pieces;

const RATE: usize = 16_000;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.first().expect("path to a 16 kHz mono wav");
    let show = args.iter().any(|a| a == "--text");
    let quick = args.iter().any(|a| a == "--quick");
    let script = std::fs::read_to_string(std::path::Path::new(path).with_extension("txt")).ok();

    let mut r = hound::WavReader::open(path)?;
    let samples: Vec<f32> = r.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
    println!("audio: {:.1} s", samples.len() as f64 / RATE as f64);

    let mut model = ParakeetTranscriber::load(&default_model_dir(), Device::Cpu)?;
    model.transcribe(&samples[..(RATE * 5).min(samples.len())], &[])?; // warm-up

    println!("\nOne pass over the whole recording (the wait after release, before)");
    println!("{:>8} {:>9} {:>7}", "audio s", "wait ms", "x real");
    let mut one_pass = String::new();
    let stretches: &[usize] = if quick { &[usize::MAX / RATE] } else { &[5, 10, 20, 30, 45, 60, 90, 120, 180, 240, 300] };
    for secs in stretches {
        let n = (secs * RATE).min(samples.len());
        let mut runs: Vec<f64> = Vec::new();
        for _ in 0..if quick { 1 } else { 3 } {
            let started = Instant::now();
            one_pass = model.transcribe(&samples[..n], &[])?;
            runs.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        runs.sort_by(f64::total_cmp);
        let audio_s = n as f64 / RATE as f64;
        let median = runs[runs.len() / 2];
        println!("{audio_s:>8.1} {median:>9.0} {:>7.1}", audio_s * 1000.0 / median);
        if n == samples.len() {
            break;
        }
    }

    // As the app does it: the audio arrives as it is spoken, and each second the next piece is
    // transcribed if one is ready. Time spent transcribing is time more audio arrives in.
    let mut pieces = Pieces::default();
    let (mut fed, mut piece_ms) = (0usize, Vec::new());
    while fed < samples.len() {
        let step = (fed + RATE).min(samples.len());
        pieces.push(&samples[fed..step]);
        fed = step;
        let started = Instant::now();
        if pieces.advance(&mut model, &[])? {
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            piece_ms.push(ms);
            let arrived = (fed + (ms / 1000.0 * RATE as f64) as usize).min(samples.len());
            pieces.push(&samples[fed..arrived]);
            fed = arrived;
        }
    }
    let started = Instant::now();
    let done = pieces.finish(&mut model, &[])?;
    let wait = started.elapsed().as_secs_f64() * 1000.0;

    println!("\nIn pieces while recording (the wait after release, now)");
    println!("  pieces done before release: {}", piece_ms.len());
    println!("  each took ms: {:?}", piece_ms.iter().map(|t| t.round() as u64).collect::<Vec<_>>());
    println!("  wait after release: {wait:.0} ms");
    let slowest = piece_ms.iter().copied().fold(0.0, f64::max);
    println!("  worst case (release just as a piece starts): {:.0} ms", wait + slowest);

    let exact = |text: &str| text.split_whitespace().map(String::from).collect::<Vec<_>>();
    println!("\nText");
    println!("  words: {} one pass, {} in pieces", exact(&one_pass).len(), exact(&done.text).len());
    println!("  words that differ between the two (punctuation and capitals count): {}", word_edits(&exact(&one_pass), &exact(&done.text)));
    if let Some(script) = &script {
        for (label, text) in [("one pass", &one_pass), ("in pieces", &done.text)] {
            println!(
                "  {label:<9} vs what was said: {} wrong words; {} counting punctuation and capitals",
                word_errors(script, text).0,
                word_edits(&exact(script), &exact(text))
            );
        }
    }
    if show {
        println!("\none pass:\n{one_pass}\n\nin pieces:\n{}", done.text);
    }
    Ok(())
}
