//! Manual check: records 3 s from the default mic, writes scratch.wav (16 kHz mono), and
//! transcribes it. Run: cargo run --release --example record

use std::time::Duration;

use utter_lib::asr::{default_model_dir, Device, ParakeetTranscriber, Transcriber};
use utter_lib::audio::{MicRecorder, Recorder};

fn main() -> anyhow::Result<()> {
    let mut asr = ParakeetTranscriber::load(&default_model_dir(), Device::Cpu)?;
    let mut mic = MicRecorder::new_default();
    println!("Recording 3 s... speak now");
    mic.start()?;
    std::thread::sleep(Duration::from_secs(3));
    let samples = mic.stop()?;
    println!("captured {} samples ({:.2} s at 16 kHz)", samples.len(), samples.len() as f32 / 16_000.0);

    let spec = hound::WavSpec { channels: 1, sample_rate: 16_000, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create("scratch.wav", spec)?;
    for s in &samples {
        w.write_sample(*s)?;
    }
    w.finalize()?;
    let peak = samples.iter().fold(0f32, |m, s| m.max(s.abs()));
    println!("peak level {peak:.3}; wrote scratch.wav");
    println!("transcript: {:?}", asr.transcribe(&samples, &[])?);
    Ok(())
}
