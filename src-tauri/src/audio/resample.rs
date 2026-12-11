//! Converts whatever the microphone gives us into what Parakeet wants: 16 kHz mono f32.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};

pub const TARGET_RATE: u32 = 16_000;

/// Downmixes interleaved audio to mono (channel average), then resamples to 16 kHz.
pub fn to_mono_16k(interleaved: &[f32], channels: u16, sample_rate: u32) -> Vec<f32> {
    let mut convert = Stream16k::new(channels, sample_rate);
    let mut out = convert.push(interleaved);
    out.extend(convert.finish());
    out
}

/// The same conversion a stretch at a time, so a recording can be handed over while it is still
/// being made. Pushing a recording in any number of parts gives the same samples as converting it
/// in one go.
pub struct Stream16k {
    channels: usize,
    /// `None` when the microphone already delivers 16 kHz.
    resampler: Option<Fft<f32>>,
    /// Interleaved samples that don't make a whole frame yet.
    part_frame: Vec<f32>,
    /// Mono audio waiting for the resampler, which takes a fixed amount at a time.
    waiting: Vec<f32>,
    /// What the resampler writes into.
    scratch: Vec<f32>,
    /// The resampler starts with this much silence, which is dropped.
    to_trim: usize,
    mono_in: usize,
    out: usize,
}

impl Stream16k {
    pub fn new(channels: u16, sample_rate: u32) -> Self {
        let resampler = (sample_rate != TARGET_RATE)
            .then(|| Fft::<f32>::new(sample_rate as usize, TARGET_RATE as usize, 1024, 1, FixedSync::Input).expect("valid resampler config"));
        let (scratch, to_trim) = match &resampler {
            Some(r) => (vec![0.0; r.output_frames_max()], r.output_delay()),
            None => (Vec::new(), 0),
        };
        Self { channels: channels.max(1) as usize, resampler, part_frame: Vec::new(), waiting: Vec::new(), scratch, to_trim, mono_in: 0, out: 0 }
    }

    /// Takes more interleaved audio and returns the 16 kHz mono that is ready so far.
    pub fn push(&mut self, interleaved: &[f32]) -> Vec<f32> {
        let mono = self.downmix(interleaved);
        self.mono_in += mono.len();
        let Some(chunk) = self.resampler.as_ref().map(|r| r.input_frames_next()) else {
            return mono;
        };
        self.waiting.extend(mono);
        let mut out = Vec::new();
        let mut used = 0;
        while self.waiting.len() - used >= chunk {
            self.resample(used, None, &mut out);
            used += chunk;
        }
        self.waiting.drain(..used);
        self.out += out.len();
        out
    }

    /// The last of the audio: what was still waiting, and what the resampler was holding back.
    pub fn finish(mut self) -> Vec<f32> {
        let Some(ratio) = self.resampler.as_ref().map(|r| r.resample_ratio()) else {
            return Vec::new();
        };
        let wanted = ((ratio * self.mono_in as f64).ceil() as usize).saturating_sub(self.out);
        let mut out = Vec::new();
        if !self.waiting.is_empty() {
            self.resample(0, Some(self.waiting.len()), &mut out);
        }
        while out.len() < wanted {
            self.resample(0, Some(0), &mut out);
        }
        out.truncate(wanted);
        out
    }

    /// Averages the channels of each whole frame; a frame cut short is kept for the next call.
    fn downmix(&mut self, interleaved: &[f32]) -> Vec<f32> {
        if self.channels == 1 {
            return interleaved.to_vec();
        }
        let mut all = std::mem::take(&mut self.part_frame);
        all.extend_from_slice(interleaved);
        let whole = all.len() - all.len() % self.channels;
        self.part_frame = all[whole..].to_vec();
        all[..whole].chunks_exact(self.channels).map(|frame| frame.iter().sum::<f32>() / self.channels as f32).collect()
    }

    /// Runs the resampler once on the waiting audio from `offset` (`partial`: fewer samples than
    /// a full chunk are left, the rest counts as silence) and appends what it produces to `out`.
    fn resample(&mut self, offset: usize, partial: Option<usize>, out: &mut Vec<f32>) {
        let resampler = self.resampler.as_mut().expect("only called when resampling");
        let input = InterleavedSlice::new(&self.waiting, 1, self.waiting.len()).expect("input adapter");
        let scratch_len = self.scratch.len();
        let mut output = InterleavedSlice::new_mut(&mut self.scratch, 1, scratch_len).expect("output adapter");
        let indexing = Indexing { input_offset: offset, output_offset: 0, active_channels_mask: None, partial_len: partial };
        let (_, produced) = resampler.process_into_buffer(&input, &mut output, Some(&indexing)).expect("resample");
        let trim = self.to_trim.min(produced);
        self.to_trim -= trim;
        out.extend_from_slice(&self.scratch[trim..produced]);
    }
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

    /// The whole clip through the resampler's own one-call method: what `to_mono_16k` did before
    /// it could work a stretch at a time.
    fn in_one_call(mono: &[f32], sample_rate: u32) -> Vec<f32> {
        let mut resampler = Fft::<f32>::new(sample_rate as usize, TARGET_RATE as usize, 1024, 1, FixedSync::Input).unwrap();
        let input = InterleavedSlice::new(mono, 1, mono.len()).unwrap();
        let mut out = vec![0.0f32; resampler.process_all_needed_output_len(mono.len())];
        let out_len = out.len();
        let mut output = InterleavedSlice::new_mut(&mut out, 1, out_len).unwrap();
        let (_, produced) = resampler.process_all_into_buffer(&input, &mut output, mono.len(), None).unwrap();
        out.truncate(produced);
        out
    }

    fn voice_like(samples: usize, sample_rate: u32) -> Vec<f32> {
        (0..samples).map(|i| (i as f32 * 220.0 * std::f32::consts::TAU / sample_rate as f32).sin() * 0.4).collect()
    }

    #[test]
    fn the_result_is_what_the_resampler_gives_for_the_whole_clip_in_one_call() {
        for (rate, samples) in [(48_000, 48_000 * 3 + 123), (44_100, 44_100 * 2), (48_000, 1024 * 5), (48_000, 700)] {
            let mono = voice_like(samples, rate);
            let (ours, reference) = (to_mono_16k(&mono, 1, rate), in_one_call(&mono, rate));
            assert_eq!(ours.len(), reference.len(), "{rate} Hz, {samples} samples");
            let worst = ours.iter().zip(&reference).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
            assert!(worst < 1e-6, "{rate} Hz, {samples} samples: differs by {worst}");
        }
    }

    #[test]
    fn audio_pushed_in_parts_gives_the_same_samples_as_in_one_go() {
        // Stereo 48 kHz, in parts of odd sizes (one of them splits a frame).
        let mono = voice_like(48_000 * 4 + 77, 48_000);
        let stereo: Vec<f32> = mono.iter().flat_map(|s| [*s, *s]).collect();
        let whole = to_mono_16k(&stereo, 2, 48_000);

        let mut convert = Stream16k::new(2, 48_000);
        let mut parts = Vec::new();
        let mut rest = &stereo[..];
        for size in [1, 4801, 2048, 96_000, 3, 50_000] {
            let (part, after) = rest.split_at(size.min(rest.len()));
            parts.extend(convert.push(part));
            rest = after;
        }
        parts.extend(convert.push(rest));
        parts.extend(convert.finish());
        assert_eq!(parts, whole);
    }

    #[test]
    fn no_audio_or_half_a_frame_gives_nothing() {
        assert!(to_mono_16k(&[], 2, 48_000).is_empty());
        assert!(to_mono_16k(&[], 1, 16_000).is_empty());
        // One sample of a stereo frame: not a whole frame, so there is nothing to convert.
        assert!(to_mono_16k(&[0.5], 2, 48_000).is_empty());
        let mut convert = Stream16k::new(2, 48_000);
        assert!(convert.push(&[]).is_empty());
        assert!(convert.finish().is_empty());
    }

    #[test]
    fn at_16k_audio_comes_straight_back_from_each_push() {
        let mut convert = Stream16k::new(1, 16_000);
        assert_eq!(convert.push(&[0.1, 0.2]), vec![0.1, 0.2]);
        assert_eq!(convert.push(&[0.3]), vec![0.3]);
        assert!(convert.finish().is_empty());
    }
}
