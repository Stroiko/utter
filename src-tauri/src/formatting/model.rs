//! The cleanup model file: where it lives, the release it downloads from, and its checksum.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// The version is in the name: v1 and v2 can be the same size (same architecture and
/// compression), and the startup check only compares sizes, so a new name is how a new model
/// is told apart from an old one.
pub const MODEL_FILE: &str = "utter-cleanup-v2-q4_k_m.gguf";
/// Cleanup model v2 (2026-12-09): formats messy speech-recognition punctuation; see training/.
pub const MODEL_SHA256: &str = "0d6c9e0b22b1d1f619b915d80d13bcd249549257526e39f93374c865d1fd3f90";
pub const MODEL_BYTES: u64 = 396_704_608;
/// The GitHub Release asset (tag `cleanup-model-v2`, published with Qwen's licence).
pub const RELEASE_URL: Option<&str> =
    Some("https://github.com/Stroiko/utter/releases/download/cleanup-model-v2/utter-cleanup-v2-q4_k_m.gguf");

/// `UTTER_CLEANUP_MODEL` (a local file, for development before the release is public), else
/// `%LOCALAPPDATA%\Utter\models\cleanup\<MODEL_FILE>`.
pub fn model_path_from(env: Option<OsString>, localappdata: Option<OsString>) -> PathBuf {
    if let Some(p) = env.filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    let base = localappdata.map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Utter").join("models").join("cleanup").join(MODEL_FILE)
}

pub fn model_path() -> PathBuf {
    model_path_from(std::env::var_os("UTTER_CLEANUP_MODEL"), std::env::var_os("LOCALAPPDATA"))
}

/// The model is on disk with the expected size (its hash was checked when it was downloaded).
/// A development override only has to exist.
pub fn is_ready() -> bool {
    let path = model_path();
    match std::fs::metadata(&path) {
        Ok(m) if std::env::var_os("UTTER_CLEANUP_MODEL").is_some_and(|p| !p.is_empty()) => m.is_file(),
        Ok(m) => m.len() == MODEL_BYTES,
        Err(_) => false,
    }
}

pub use crate::download::{finish_download, sha256_file};

/// Downloads the model from `url` into place, reporting (bytes so far, total). Stops early when
/// `cancel` is set. Any failure leaves no partial file behind.
pub fn download(url: &str, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool) -> anyhow::Result<()> {
    // Always the real location: never overwrite a development file set by UTTER_CLEANUP_MODEL.
    let dest = model_path_from(None, std::env::var_os("LOCALAPPDATA"));
    crate::download::download_to(url, &dest, MODEL_BYTES, MODEL_SHA256, progress, cancel)?;
    let dir = dest.parent().ok_or_else(|| anyhow::anyhow!("bad model path"))?;
    remove_stale_models(dir, std::env::var_os("UTTER_CLEANUP_MODEL").filter(|p| !p.is_empty()).as_deref().map(Path::new));
    Ok(())
}

/// Earlier versions' file names, deleted once the current model has downloaded. Only these: a
/// newer version or a file the user put there is left alone.
const OLDER_MODEL_FILES: &[&str] = &["utter-cleanup-q4_k_m.gguf", "utter-cleanup-v1-q4_k_m.gguf"];

/// Deletes earlier versions of the cleanup model from `dir` (after an update), except `keep`
/// (the development override, which may use an old name).
pub fn remove_stale_models(dir: &Path, keep: Option<&Path>) {
    let same = |a: &Path, b: &Path| a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y);
    for name in OLDER_MODEL_FILES.iter().filter(|n| **n != MODEL_FILE) {
        let path = dir.join(name);
        if !keep.is_some_and(|k| same(k, &path)) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Deletes the downloaded model (a development override is left alone).
pub fn remove() -> anyhow::Result<()> {
    if std::env::var_os("UTTER_CLEANUP_MODEL").is_some_and(|p| !p.is_empty()) {
        return Ok(());
    }
    let path = model_path();
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("utter-model-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn sha256_of_known_bytes() {
        let p = temp("abc.bin", b"abc");
        assert_eq!(sha256_file(&p).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn verify_rejects_wrong_hash_and_removes_part() {
        let part = temp("bad.part", b"abc");
        let dest = part.with_extension("gguf");
        assert!(finish_download(&part, &dest, 3, &"0".repeat(64)).is_err());
        assert!(!part.exists(), "a bad download is deleted");
        assert!(!dest.exists());
    }

    #[test]
    fn verify_rejects_wrong_length() {
        let part = temp("short.part", b"ab");
        let dest = part.with_extension("gguf");
        assert!(finish_download(&part, &dest, 3, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad").is_err());
        assert!(!part.exists());
    }

    #[test]
    fn verify_accepts_and_moves_a_good_download() {
        let part = temp("good.part", b"abc");
        let dest = part.with_extension("gguf");
        finish_download(&part, &dest, 3, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad").unwrap();
        assert!(dest.exists() && !part.exists());
    }

    #[test]
    fn removing_stale_models_keeps_only_the_current_one() {
        let dir = std::env::temp_dir().join(format!("utter-stale-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let names = ["utter-cleanup-q4_k_m.gguf", "utter-cleanup-v1-q4_k_m.gguf", MODEL_FILE, "utter-cleanup-v9-q4_k_m.gguf", "utter-cleanup-mine.gguf"];
        for name in names {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        remove_stale_models(&dir, None);
        assert!(dir.join(MODEL_FILE).exists(), "the current model stays");
        assert!(!dir.join("utter-cleanup-q4_k_m.gguf").exists(), "the unversioned v1 name goes");
        assert!(!dir.join("utter-cleanup-v1-q4_k_m.gguf").exists(), "v1 goes");
        assert!(dir.join("utter-cleanup-v9-q4_k_m.gguf").exists(), "a newer version stays");
        assert!(dir.join("utter-cleanup-mine.gguf").exists(), "the user's own file stays");
    }

    #[test]
    fn the_development_override_is_never_removed() {
        let dir = std::env::temp_dir().join(format!("utter-stale-keep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("utter-cleanup-v1-q4_k_m.gguf");
        std::fs::write(&old, b"x").unwrap();
        remove_stale_models(&dir, Some(&old));
        assert!(old.exists());
    }

    #[test]
    fn the_file_name_carries_the_version() {
        assert!(MODEL_FILE.starts_with("utter-cleanup-v") && MODEL_FILE.ends_with(".gguf"));
    }

    #[test]
    fn env_override_wins() {
        assert_eq!(model_path_from(Some("D:/m.gguf".into()), Some("C:/L".into())), PathBuf::from("D:/m.gguf"));
        assert_eq!(model_path_from(None, Some("C:/L".into())), PathBuf::from("C:/L").join("Utter").join("models").join("cleanup").join(MODEL_FILE));
    }
}
