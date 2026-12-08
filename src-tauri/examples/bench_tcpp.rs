//! M2a Task 1 spike: transcribe.cpp (GGUF) speed and vocabulary boosting on the fixtures.
//! Run: cargo run --release --example bench_tcpp

use std::path::{Path, PathBuf};
use std::time::Instant;

use transcribe_cpp::{Model, RunOptions};

fn wav(path: &str) -> Vec<f32> {
    let mut r = hound::WavReader::open(path).expect("fixture");
    assert_eq!(r.spec().sample_rate, 16_000);
    r.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect()
}

fn model_dir() -> PathBuf {
    Path::new(&std::env::var("LOCALAPPDATA").unwrap()).join("Utter/models/parakeet-tdt-0.6b-v2-gguf")
}

fn main() -> anyhow::Result<()> {
    let vocab: Vec<String> = ["Kubernetes", "Tauri", "Siobhan", "Medusa"].map(String::from).to_vec();
    let fixtures = [("sample", wav("tests/fixtures/sample-en.wav")), ("names", wav("tests/fixtures/names-en.wav"))];

    let only = std::env::var("QUANT").ok();
    for quant in ["Q8_0", "Q5_K_M"].into_iter().filter(|q| only.as_deref().map_or(true, |o| o == *q)) {
        let path = model_dir().join(format!("parakeet-tdt-0.6b-v2-{quant}.gguf"));
        let t0 = Instant::now();
        let model = Model::load(&path)?;
        let mut session = model.session()?;
        println!("== {quant}: load {} ms", t0.elapsed().as_millis());

        for (name, pcm) in &fixtures {
            for (label, opts) in [
                ("no vocab", RunOptions::default()),
                ("vocab", RunOptions { vocabulary: vocab.clone(), ..Default::default() }),
            ] {
                let text = session.run(pcm, &opts)?.text; // warm-up
                let mut runs: Vec<f64> = (0..10)
                    .map(|_| {
                        let s = Instant::now();
                        session.run(pcm, &opts).unwrap();
                        s.elapsed().as_secs_f64() * 1000.0
                    })
                    .collect();
                runs.sort_by(|a, b| a.partial_cmp(b).unwrap());
                println!("  {name:<6} {label:<8} median {:>4.0} ms  \"{}\"", runs[5], text.trim());
            }
        }
    }
    Ok(())
}
