//! Speech recognition. Everything above this module talks to the `Transcriber` trait only.

mod model_paths;
mod parakeet;

pub use model_paths::default_model_dir;
pub use parakeet::ParakeetTranscriber;

/// Turns 16 kHz mono f32 samples into text.
pub trait Transcriber: Send {
    fn transcribe(&mut self, samples_16k_mono: &[f32]) -> anyhow::Result<String>;
}

/// Where inference runs. CPU works on every PC; DirectML is an optional speed-up on any GPU vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Cpu,
    DirectMl,
}
