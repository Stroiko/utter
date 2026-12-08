//! Converts whatever the microphone gives us into what Parakeet wants: 16 kHz mono f32.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

pub const TARGET_RATE: u32 = 16_000;

/// Downmixes interleaved audio to mono (channel average), then resamples to 16 kHz.
pub fn to_mono_16k(interleaved: &[f32], channels: u16, sample_rate: u32) -> Vec<f32> {
    let channels = channels.max(1) as usize;
    let mono: Vec<f32> = if channels == 1 {
        interleaved.to_vec()
    } else {
        interleaved
            .chunks_exact(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect()
    };
    if sample_rate == TARGET_RATE || mono.is_empty() {
        return mono;
    }

    let mut resampler = Fft::<f32>::new(sample_rate as usize, TARGET_RATE as usize, 1024, 1, FixedSync::Input)
        .expect("valid resampler config");
    let input = InterleavedSlice::new(&mono, 1, mono.len()).expect("input adapter");
    let mut out = vec![0.0f32; resampler.process_all_needed_output_len(mono.len())];
    let out_len = out.len();
    let mut output = rubato::audioadapter_buffers::direct::InterleavedSlice::new_mut(&mut out, 1, out_len)
        .expect("output adapter");
    let (_, produced) = resampler
        .process_all_into_buffer(&input, &mut output, mono.len(), None)
        .expect("resample");
    out.truncate(produced);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_48k_one_second_becomes_16000_samples() {
        let input = vec![0.25f32; 48_000 * 2];
        let out = to_mono_16k(&input, 2, 48_000);
        assert!((out.len() as i64 - 16_000).abs() <= 1, "len {}", out.len());
    }

    #[test]
    fn mono_16k_is_passthrough() {
        let input: Vec<f32> = (0..1600).map(|i| (i as f32 * 0.01).sin()).collect();
        assert_eq!(to_mono_16k(&input, 1, 16_000), input);
    }

    #[test]
    fn stereo_downmix_averages_channels() {
        let input = [1.0f32, -1.0].repeat(16_000);
        let out = to_mono_16k(&input, 2, 16_000);
        assert_eq!(out.len(), 16_000);
        assert!(out.iter().all(|s| s.abs() < 1e-6));
    }
}
