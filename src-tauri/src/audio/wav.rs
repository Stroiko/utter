//! Saved dictation audio: 16 kHz mono 16-bit PCM WAV files.

use std::path::Path;

use anyhow::{bail, Context};

const SPEC: hound::WavSpec = hound::WavSpec { channels: 1, sample_rate: 16_000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };

pub fn write_16k_mono(path: &Path, samples: &[f32]) -> anyhow::Result<()> {
    let mut w = hound::WavWriter::create(path, SPEC).with_context(|| format!("creating {}", path.display()))?;
    for &s in samples {
        w.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16)?;
    }
    w.finalize()?;
    Ok(())
}

pub fn read_16k_mono(path: &Path) -> anyhow::Result<Vec<f32>> {
    let mut r = hound::WavReader::open(path).with_context(|| format!("opening {}", path.display()))?;
    let spec = r.spec();
    if spec.channels != 1 || spec.sample_rate != 16_000 || spec.bits_per_sample != 16 || spec.sample_format != hound::SampleFormat::Int {
        bail!("{} isn't 16 kHz mono 16-bit audio", path.display());
    }
    Ok(r.samples::<i16>().map(|s| s.map(|s| s as f32 / i16::MAX as f32)).collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_roundtrip_is_close() {
        let dir = std::env::temp_dir().join(format!("utter-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("1.wav");
        let samples: Vec<f32> = (0..1600).map(|i| (i as f32 * 0.05).sin() * 0.8).collect();
        write_16k_mono(&path, &samples).unwrap();
        let back = read_16k_mono(&path).unwrap();
        assert_eq!(back.len(), samples.len());
        let max_err = samples.iter().zip(&back).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(max_err < 1e-4, "{max_err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn out_of_range_samples_are_clamped() {
        let dir = std::env::temp_dir().join(format!("utter-wav-clamp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("1.wav");
        write_16k_mono(&path, &[2.0, -2.0]).unwrap();
        let back = read_16k_mono(&path).unwrap();
        assert!(back[0] > 0.99 && back[1] < -0.99, "{back:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
