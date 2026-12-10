//! The speech recognition model: downloaded from Utter's own GitHub release the first time Utter
//! runs, then checked by size at every start (its checksum was checked when it downloaded).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use serde::Serialize;

use crate::asr::{default_model_dir, MODEL_FILE};

/// NVIDIA Parakeet TDT 0.6B v2 (CC-BY-4.0), the Q5_K_M GGUF conversion published by the
/// transcribe.cpp project, re-hosted unchanged as a release asset (tag `speech-model-v1`).
pub const RELEASE_URL: &str =
    "https://github.com/Stroiko/utter/releases/download/speech-model-v1/parakeet-tdt-0.6b-v2-Q5_K_M.gguf";
pub const MODEL_SHA256: &str = "dfa904520b95451599683613fea47766c378c5fdf5d8cddf48151226b6eaec85";
pub const MODEL_BYTES: u64 = 539_012_608;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SpeechModelState {
    Missing,
    Ready,
    Downloading { done: u64, total: u64 },
    Error { message: String },
}

pub fn model_path_in(dir: &std::path::Path) -> PathBuf {
    dir.join(MODEL_FILE)
}

/// The model file is there with the expected size.
pub fn is_present(dir: &std::path::Path) -> bool {
    std::fs::metadata(model_path_in(dir)).is_ok_and(|m| m.is_file() && m.len() == MODEL_BYTES)
}

type Fetch = dyn Fn(&mut dyn FnMut(u64, u64), &AtomicBool) -> anyhow::Result<()> + Send + Sync;

/// Owns the download and tells the dictation thread when the model is ready.
pub struct SpeechModel {
    state: Mutex<SpeechModelState>,
    ready: Condvar,
    cancel: AtomicBool,
    fetch: Box<Fetch>,
    emit: Box<dyn Fn(&SpeechModelState) + Send + Sync>,
}

impl SpeechModel {
    /// The real model in `%LOCALAPPDATA%\Utter\models`, downloaded from the release.
    pub fn new(emit: Box<dyn Fn(&SpeechModelState) + Send + Sync>) -> Arc<Self> {
        let dir = default_model_dir();
        let present = is_present(&dir);
        Self::with(
            present,
            Box::new(move |progress, cancel| {
                crate::download::download_to(RELEASE_URL, &model_path_in(&dir), MODEL_BYTES, MODEL_SHA256, progress, cancel)
            }),
            emit,
        )
    }

    fn with(present: bool, fetch: Box<Fetch>, emit: Box<dyn Fn(&SpeechModelState) + Send + Sync>) -> Arc<Self> {
        let state = if present { SpeechModelState::Ready } else { SpeechModelState::Missing };
        Arc::new(Self { state: Mutex::new(state), ready: Condvar::new(), cancel: AtomicBool::new(false), fetch, emit })
    }

    pub fn state(&self) -> SpeechModelState {
        self.state.lock().unwrap().clone()
    }

    fn set(&self, state: SpeechModelState) {
        let ready = state == SpeechModelState::Ready;
        *self.state.lock().unwrap() = state.clone();
        if ready {
            self.ready.notify_all();
        }
        (self.emit)(&state);
    }

    /// Starts the download in the background unless the model is ready or already downloading.
    pub fn start_download(self: &Arc<Self>) {
        {
            let mut state = self.state.lock().unwrap();
            if !matches!(*state, SpeechModelState::Missing | SpeechModelState::Error { .. }) {
                return;
            }
            *state = SpeechModelState::Downloading { done: 0, total: MODEL_BYTES };
        }
        (self.emit)(&self.state());
        self.cancel.store(false, Ordering::Relaxed);
        let me = self.clone();
        let spawned = std::thread::Builder::new().name("utter-speech-model".into()).spawn(move || me.run_download());
        if let Err(e) = spawned {
            self.set(SpeechModelState::Error { message: format!("couldn't start the download: {e}") });
        }
    }

    fn run_download(&self) {
        log::info!("speech model: downloading");
        // About one progress event per MB, not one per read.
        let mut last = 0u64;
        let mut progress = |done: u64, total: u64| {
            if done - last >= 1 << 20 || done == total {
                last = done;
                self.set(SpeechModelState::Downloading { done, total });
            }
        };
        match (self.fetch)(&mut progress, &self.cancel) {
            Ok(()) => {
                log::info!("speech model: downloaded and checked");
                self.set(SpeechModelState::Ready);
            }
            Err(e) => {
                log::warn!("speech model: download failed: {e:#}");
                self.set(SpeechModelState::Error { message: format!("{e:#}") });
            }
        }
    }

    /// Stops a running download (Utter is closing).
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Blocks until the model is ready.
    pub fn wait_ready(&self) {
        let mut state = self.state.lock().unwrap();
        while *state != SpeechModelState::Ready {
            state = self.ready.wait(state).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn quiet() -> Box<dyn Fn(&SpeechModelState) + Send + Sync> {
        Box::new(|_| {})
    }

    #[test]
    fn a_present_model_is_ready_without_a_download() {
        let m = SpeechModel::with(true, Box::new(|_, _| panic!("no download")), quiet());
        assert_eq!(m.state(), SpeechModelState::Ready);
        m.start_download();
        m.wait_ready();
    }

    #[test]
    fn a_finished_download_wakes_the_waiting_dictation_thread() {
        let m = SpeechModel::with(
            false,
            Box::new(|progress, _| {
                progress(MODEL_BYTES, MODEL_BYTES);
                Ok(())
            }),
            quiet(),
        );
        let (tx, rx) = mpsc::channel();
        let waiter = m.clone();
        std::thread::spawn(move || {
            waiter.wait_ready();
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err(), "not ready before the download");
        m.start_download();
        rx.recv_timeout(Duration::from_secs(5)).expect("woken once downloaded");
        assert_eq!(m.state(), SpeechModelState::Ready);
    }

    #[test]
    fn a_failed_download_can_be_retried() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let c = calls.clone();
        let (tx, rx) = mpsc::channel();
        let m = SpeechModel::with(
            false,
            Box::new(move |_, _| {
                if c.fetch_add(1, Ordering::SeqCst) == 0 {
                    anyhow::bail!("couldn't connect")
                }
                Ok(())
            }),
            Box::new(move |s| {
                let _ = tx.send(s.clone());
            }),
        );
        m.start_download();
        let failed = loop {
            match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                SpeechModelState::Error { message } => break message,
                _ => continue,
            }
        };
        assert!(failed.contains("couldn't connect"));
        m.start_download();
        m.wait_ready();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_second_start_while_downloading_does_nothing() {
        let (go_tx, go_rx) = mpsc::channel::<()>();
        let go_rx = Mutex::new(go_rx);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let c = calls.clone();
        let m = SpeechModel::with(
            false,
            Box::new(move |_, _| {
                c.fetch_add(1, Ordering::SeqCst);
                go_rx.lock().unwrap().recv().unwrap();
                Ok(())
            }),
            quiet(),
        );
        m.start_download();
        m.start_download();
        go_tx.send(()).unwrap();
        m.wait_ready();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn only_a_complete_file_counts_as_present() {
        let dir = std::env::temp_dir().join(format!("utter-speech-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!is_present(&dir));
        std::fs::write(model_path_in(&dir), b"partial").unwrap();
        assert!(!is_present(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
