use std::path::Path;

use anyhow::Context;
use transcribe_rs::onnx::parakeet::{ParakeetModel, ParakeetParams};
use transcribe_rs::onnx::Quantization;
use transcribe_rs::{set_ort_accelerator, OrtAccelerator};

use super::{Device, Transcriber};

/// NVIDIA Parakeet TDT 0.6B v2 (int8 ONNX) via transcribe-rs. Load once and keep it warm.
pub struct ParakeetTranscriber {
    model: ParakeetModel,
    device: Device,
}

impl ParakeetTranscriber {
    /// `DirectMl` silently falls back to CPU inside ONNX Runtime if no usable GPU is found.
    pub fn load(model_dir: &Path, device: Device) -> anyhow::Result<Self> {
        set_ort_accelerator(match device {
            Device::Cpu => OrtAccelerator::CpuOnly,
            Device::DirectMl => OrtAccelerator::DirectMl,
        });
        let model = ParakeetModel::load(model_dir, &Quantization::Int8)
            .with_context(|| format!("loading Parakeet from {}", model_dir.display()))?;
        log::info!("Parakeet loaded on {device:?} from {}", model_dir.display());
        Ok(Self { model, device })
    }

    pub fn device(&self) -> Device {
        self.device
    }
}

impl Transcriber for ParakeetTranscriber {
    fn transcribe(&mut self, samples_16k_mono: &[f32]) -> anyhow::Result<String> {
        if samples_16k_mono.is_empty() {
            return Ok(String::new());
        }
        let result = self
            .model
            .transcribe_with(samples_16k_mono, &ParakeetParams::default())
            .context("Parakeet inference")?;
        Ok(result.text.trim().to_string())
    }
}
