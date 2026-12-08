//! Times Parakeet on the test fixture: one load, one warm-up, then 10 timed runs per device.
//! Run: cargo run --release --example bench_asr

use std::path::Path;
use std::time::Instant;

use utter_lib::asr::{default_model_dir, Device, ParakeetTranscriber, Transcriber};

fn main() -> anyhow::Result<()> {
    let samples = transcribe_rs::audio::read_wav_samples(Path::new("tests/fixtures/sample-en.wav"))?;
    let audio_ms = samples.len() as f64 / 16.0;
    println!("audio: {audio_ms:.0} ms");

    for device in [Device::Cpu, Device::DirectMl] {
        let t0 = Instant::now();
        let mut t = ParakeetTranscriber::load(&default_model_dir(), device)?;
        let load_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let text = t.transcribe(&samples)?; // warm-up
        let mut runs: Vec<f64> = (0..10)
            .map(|_| {
                let t = {
                    let s = Instant::now();
                    t.transcribe(&samples).unwrap();
                    s.elapsed().as_secs_f64() * 1000.0
                };
                t
            })
            .collect();
        runs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!(
            "{device:?}: load {load_ms:.0} ms | median {:.0} ms | min {:.0} | max {:.0} | {:.0}x real time\n  \"{text}\"",
            runs[5], runs[0], runs[9], audio_ms / runs[5]
        );
    }
    Ok(())
}
