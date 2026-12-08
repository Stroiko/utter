//! Work for the dictation thread, which owns the one warm speech model. Hotkey events and Retry
//! jobs share one queue, so the model is never used by two threads and runs in arrival order.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use anyhow::anyhow;

use crate::hotkey::HotkeyEvent;

pub const RETRY_TIMEOUT: Duration = Duration::from_secs(30);

/// Longest clip Retry accepts (60 s at 16 kHz). Retry runs on the dictation thread, so this bounds
/// how long a queued hotkey press can wait (about 2–3 s of model time on CPU).
pub const MAX_RETRY_SAMPLES: usize = 60 * 16_000;

pub enum Work {
    Hotkey(HotkeyEvent),
    /// Transcribe audio with the current dictionary plus `extra_vocabulary` and reply with the text.
    Retranscribe { samples: Vec<f32>, extra_vocabulary: Vec<String>, reply: Sender<anyhow::Result<String>> },
}

/// Handle the UI commands use to queue work on the dictation thread.
#[derive(Clone)]
pub struct Engine {
    tx: Sender<Work>,
}

impl Engine {
    pub fn new(tx: Sender<Work>) -> Self {
        Self { tx }
    }

    /// Blocks until the dictation thread replies (at most `RETRY_TIMEOUT`).
    pub fn retranscribe(&self, samples: Vec<f32>) -> anyhow::Result<String> {
        self.retranscribe_with(samples, Vec::new())
    }

    /// Like `retranscribe`, with extra words boosted on top of the dictionary (to check a candidate
    /// word before offering it).
    pub fn retranscribe_with(&self, samples: Vec<f32>, extra_vocabulary: Vec<String>) -> anyhow::Result<String> {
        if samples.len() > MAX_RETRY_SAMPLES {
            return Err(anyhow!("Retry works on dictations up to 60 seconds"));
        }
        let (reply, rx) = mpsc::channel();
        self.tx
            .send(Work::Retranscribe { samples, extra_vocabulary, reply })
            .map_err(|_| anyhow!("Dictation isn't running, so Retry isn't available"))?;
        match rx.recv_timeout(RETRY_TIMEOUT) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => Err(anyhow!("Utter is still starting or busy; try again in a moment")),
            Err(RecvTimeoutError::Disconnected) => Err(anyhow!("Dictation isn't running, so Retry isn't available")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retranscribe_returns_the_dictation_threads_reply() {
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            if let Ok(Work::Retranscribe { samples, reply, .. }) = rx.recv() {
                reply.send(Ok(format!("{} samples", samples.len()))).unwrap();
            }
        });
        assert_eq!(Engine::new(tx).retranscribe(vec![0.0; 3]).unwrap(), "3 samples");
        worker.join().unwrap();
    }

    #[test]
    fn retranscribe_refuses_clips_longer_than_the_retry_limit_without_queueing() {
        let (tx, rx) = mpsc::channel();
        let samples = vec![0.0; MAX_RETRY_SAMPLES + 1];
        let err = Engine::new(tx).retranscribe(samples).unwrap_err();
        assert!(err.to_string().contains("60 seconds"), "{err}");
        assert!(rx.try_recv().is_err(), "nothing queued for the dictation thread");
    }

    #[test]
    fn retranscribe_with_sends_extra_vocabulary() {
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            if let Ok(Work::Retranscribe { extra_vocabulary, reply, .. }) = rx.recv() {
                reply.send(Ok(extra_vocabulary.join(","))).unwrap();
            }
        });
        assert_eq!(Engine::new(tx).retranscribe_with(vec![0.0; 3], vec!["Medusa".into()]).unwrap(), "Medusa");
        worker.join().unwrap();
    }

    #[test]
    fn retranscribe_errors_when_the_dictation_thread_is_gone() {
        let (tx, rx) = mpsc::channel::<Work>();
        drop(rx);
        let err = Engine::new(tx).retranscribe(vec![]).unwrap_err();
        assert!(err.to_string().contains("isn't running"), "{err}");
    }

    #[test]
    fn retranscribe_errors_when_the_job_is_dropped_unanswered() {
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || drop(rx.recv()));
        let err = Engine::new(tx).retranscribe(vec![]).unwrap_err();
        assert!(err.to_string().contains("isn't running"), "{err}");
        worker.join().unwrap();
    }
}
