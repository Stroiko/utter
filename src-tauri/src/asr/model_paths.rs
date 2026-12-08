use std::path::PathBuf;

pub const MODEL_DIR_NAME: &str = "parakeet-tdt-0.6b-v2-gguf";
/// NVIDIA Parakeet TDT 0.6B v2, Q5_K_M GGUF conversion by transcribe.cpp (CC-BY-4.0).
pub const MODEL_FILE: &str = "parakeet-tdt-0.6b-v2-Q5_K_M.gguf";

/// `%LOCALAPPDATA%\Utter\models\parakeet-tdt-0.6b-v2-gguf`
pub fn default_model_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Utter").join("models").join(MODEL_DIR_NAME)
}
