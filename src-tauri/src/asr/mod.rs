//! Speech recognition. Everything above this module talks to the `Transcriber` trait only.

mod model_paths;
mod parakeet;

pub use model_paths::{default_model_dir, MODEL_FILE};
pub use parakeet::ParakeetTranscriber;

/// Turns 16 kHz mono f32 samples into text. `vocabulary` is the user's dictionary: the decoder
/// favours these words when it is unsure (word boosting), without changing the model.
pub trait Transcriber: Send {
    fn transcribe(&mut self, samples_16k_mono: &[f32], vocabulary: &[String]) -> anyhow::Result<String>;
}

/// Where inference runs. CPU works on every PC, so it is the only option today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Cpu,
}
