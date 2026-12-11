//! Speech recognition. Everything above this module talks to the `Transcriber` trait only.

mod model_paths;
mod parakeet;

pub use model_paths::{default_model_dir, MODEL_FILE};
pub use parakeet::ParakeetTranscriber;

/// The speech engine is built for x86-64 with SSE4.2, AVX2, FMA, F16C and BMI1/2 (see the repo's
/// `.cargo/config.toml`; MSVC's /arch:AVX2 also emits BMI1). On a CPU without them it would crash
/// with an illegal instruction. `Err` names what's missing.
pub fn cpu_supported() -> Result<(), String> {
    #[cfg(target_arch = "x86_64")]
    {
        let missing: Vec<&str> = [
            ("SSE4.2", std::arch::is_x86_feature_detected!("sse4.2")),
            ("AVX", std::arch::is_x86_feature_detected!("avx")),
            ("AVX2", std::arch::is_x86_feature_detected!("avx2")),
            ("FMA", std::arch::is_x86_feature_detected!("fma")),
            ("F16C", std::arch::is_x86_feature_detected!("f16c")),
            ("BMI1", std::arch::is_x86_feature_detected!("bmi1")),
            ("BMI2", std::arch::is_x86_feature_detected!("bmi2")),
        ]
        .into_iter()
        .filter(|(_, ok)| !ok)
        .map(|(name, _)| name)
        .collect();
        if !missing.is_empty() {
            return Err(format!(
                "This PC's processor doesn't support {}, which Utter's speech engine needs (Intel from 2013 or any AMD Ryzen).",
                missing.join(", ")
            ));
        }
    }
    Ok(())
}

/// Turns 16 kHz mono f32 samples into text. `vocabulary` is the user's dictionary: the decoder
/// favours these words when it is unsure (word boosting), without changing the model.
pub trait Transcriber: Send {
    fn transcribe(&mut self, samples_16k_mono: &[f32], vocabulary: &[String]) -> anyhow::Result<String>;

    /// The same transcript as separate words, each with when it was said. Long dictations are
    /// transcribed in overlapping pieces, and the times say which piece a word belongs to.
    fn transcribe_words(&mut self, samples_16k_mono: &[f32], vocabulary: &[String]) -> anyhow::Result<Vec<Word>>;
}

/// One word of a transcript (with its punctuation) and when it was said, counted from the start
/// of the audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// Where inference runs. CPU works on every PC, so it is the only option today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Cpu,
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_build_pc_meets_the_cpu_floor() {
        assert_eq!(super::cpu_supported(), Ok(()));
    }
}
