use std::path::Path;
use std::sync::Once;

use anyhow::Context;
use transcribe_cpp::{Model, RunOptions, Session};

use super::{Device, Transcriber, MODEL_FILE};

/// NVIDIA Parakeet TDT 0.6B v2 (GGUF) via transcribe.cpp. Load once and keep it warm.
pub struct ParakeetTranscriber {
    // The session borrows nothing from the model at the Rust level, but keep the model alive
    // alongside it for clarity.
    _model: Model,
    session: Session,
}

impl ParakeetTranscriber {
    pub fn load(model_dir: &Path, device: Device) -> anyhow::Result<Self> {
        // The native library prints to stderr by default, including dictionary words it skips.
        // Route it through the `log` crate instead, where the app filters it (target "transcribe_cpp").
        static ROUTE_LOGS: Once = Once::new();
        ROUTE_LOGS.call_once(transcribe_cpp::init_logging);

        let path = model_dir.join(MODEL_FILE);
        let model = Model::load(&path).with_context(|| format!("loading {}", path.display()))?;
        let session = model.session().context("creating transcription session")?;
        log::info!("Parakeet loaded on {device:?} from {}", path.display());
        Ok(Self { _model: model, session })
    }
}

impl Transcriber for ParakeetTranscriber {
    fn transcribe(&mut self, samples_16k_mono: &[f32], vocabulary: &[String]) -> anyhow::Result<String> {
        if samples_16k_mono.is_empty() {
            return Ok(String::new());
        }
        let options = RunOptions { vocabulary: vocabulary.to_vec(), ..Default::default() };
        let result = self.session.run(samples_16k_mono, &options).context("Parakeet inference")?;
        Ok(result.text.trim().to_string())
    }
}
