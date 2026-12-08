//! Times Parakeet on a fixture: one load, one warm-up, then 10 timed runs, with and without a
//! vocabulary. Run: cargo run --release --example bench_asr [-- path/to/16k-mono.wav] [-- words...]

use std::time::Instant;

use utter_lib::asr::{default_model_dir, Device, ParakeetTranscriber, Transcriber};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| "tests/fixtures/sample-en.wav".into());
    let vocab: Vec<String> = args.collect();

    let mut r = hound::WavReader::open(&path)?;
    let samples: Vec<f32> = r.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
    println!("audio: {:.0} ms", samples.len() as f64 / 16.0);

    let t0 = Instant::now();
    let mut t = ParakeetTranscriber::load(&default_model_dir(), Device::Cpu)?;
    println!("load: {} ms", t0.elapsed().as_millis());

    for (label, v) in [("no vocab", Vec::new()), ("vocab", vocab.clone())] {
        if label == "vocab" && vocab.is_empty() {
            continue;
        }
        let text = t.transcribe(&samples, &v)?;
        let mut runs: Vec<f64> = (0..10)
            .map(|_| {
                let s = Instant::now();
                t.transcribe(&samples, &v).unwrap();
                s.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        runs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!("{label}: median {:.0} ms (min {:.0}, max {:.0})\n  \"{text}\"", runs[5], runs[0], runs[9]);
    }
    Ok(())
}
