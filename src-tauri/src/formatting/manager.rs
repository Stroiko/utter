//! Smart formatting's state, shared by Settings (switch, download) and the dictation thread.
//! Slow work (loading the model, downloading, stopping the server) happens on background threads,
//! so neither Settings nor a dictation ever waits on it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use super::client::CleanupServer;
use super::model;
use crate::pipeline::Formatter;
use crate::store::Store;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ModelState {
    Missing,
    Downloading { done: u64, total: u64 },
    Ready,
    Starting,
    Running,
    Error { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormattingStatus {
    pub enabled: bool,
    /// The model can be downloaded (the release exists, or a development file is set).
    pub published: bool,
    pub model: ModelState,
    pub size_bytes: u64,
}

/// Called whenever the status changes (the app forwards it to Settings as `utter://formatting`).
pub type Notify = Box<dyn Fn(FormattingStatus) + Send + Sync>;

pub struct FormattingManager {
    store: Arc<Store>,
    exe: PathBuf,
    server: Mutex<Option<CleanupServer>>,
    state: Mutex<ModelState>,
    cancel: AtomicBool,
    notify: Notify,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl FormattingManager {
    pub fn new(store: Arc<Store>, exe: PathBuf, notify: Notify) -> Arc<Self> {
        let state = if model::is_ready() { ModelState::Ready } else { ModelState::Missing };
        Arc::new(Self { store, exe, server: Mutex::new(None), state: Mutex::new(state), cancel: AtomicBool::new(false), notify })
    }

    pub fn status(&self) -> FormattingStatus {
        FormattingStatus {
            enabled: self.store.smart_formatting().unwrap_or(false),
            published: model::RELEASE_URL.is_some() || std::env::var_os("UTTER_CLEANUP_MODEL").is_some_and(|p| !p.is_empty()),
            model: lock(&self.state).clone(),
            size_bytes: model::MODEL_BYTES,
        }
    }

    fn set_state(&self, state: ModelState) {
        *lock(&self.state) = state;
        (self.notify)(self.status());
    }

    /// At app start: bring the server up if the user left smart formatting on.
    pub fn resume(self: &Arc<Self>) {
        if self.store.smart_formatting().unwrap_or(false) && model::is_ready() {
            self.start_server();
        }
    }

    pub fn set_enabled(self: &Arc<Self>, on: bool) -> anyhow::Result<()> {
        self.store.set_smart_formatting(on)?;
        log::info!("formatting: {}", if on { "on" } else { "off" });
        if on {
            if model::is_ready() {
                self.start_server();
            } else {
                (self.notify)(self.status());
            }
        } else {
            self.stop_server();
        }
        Ok(())
    }

    fn start_server(self: &Arc<Self>) {
        if lock(&self.server).is_some() || matches!(*lock(&self.state), ModelState::Starting) {
            return;
        }
        self.set_state(ModelState::Starting);
        let me = self.clone();
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            match CleanupServer::start(&me.exe, &model::model_path()) {
                // Turned off while it was loading: discard it.
                Ok(server) if !me.store.smart_formatting().unwrap_or(false) => {
                    drop(server);
                    me.set_state(ModelState::Ready);
                }
                Ok(server) => {
                    *lock(&me.server) = Some(server);
                    log::info!("formatting: model loaded in {} ms", started.elapsed().as_millis());
                    me.set_state(ModelState::Running);
                }
                Err(e) => {
                    log::error!("formatting: {e:#}");
                    me.set_state(ModelState::Error { message: format!("{e:#}") });
                }
            }
        });
    }

    /// Stops the server off the calling thread (a dictation may be mid-request).
    fn stop_server(&self) {
        let server = lock(&self.server).take();
        if server.is_some() {
            std::thread::spawn(move || drop(server));
        }
        self.set_state(if model::is_ready() { ModelState::Ready } else { ModelState::Missing });
    }

    pub fn start_download(self: &Arc<Self>) {
        let Some(url) = model::RELEASE_URL else {
            self.set_state(ModelState::Error { message: "The formatting model isn't published yet.".into() });
            return;
        };
        if matches!(*lock(&self.state), ModelState::Downloading { .. }) {
            return;
        }
        self.cancel.store(false, Ordering::Relaxed);
        self.set_state(ModelState::Downloading { done: 0, total: model::MODEL_BYTES });
        let me = self.clone();
        std::thread::spawn(move || {
            let mut last_pct = 0;
            let mut progress = |done: u64, total: u64| {
                let pct = done * 100 / total.max(1);
                if pct != last_pct {
                    last_pct = pct;
                    me.set_state(ModelState::Downloading { done, total });
                }
            };
            match model::download(url, &mut progress, &me.cancel) {
                Ok(()) => {
                    log::info!("formatting: model downloaded");
                    me.set_state(ModelState::Ready);
                    if me.store.smart_formatting().unwrap_or(false) {
                        me.start_server();
                    }
                }
                Err(_) if me.cancel.load(Ordering::Relaxed) => me.set_state(ModelState::Missing),
                Err(e) => {
                    log::error!("formatting: download failed: {e:#}");
                    me.set_state(ModelState::Error { message: format!("Download failed: {e:#}") });
                }
            }
        });
    }

    pub fn cancel_download(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn remove_model(&self) -> anyhow::Result<()> {
        self.stop_server();
        model::remove()?;
        self.set_state(if model::is_ready() { ModelState::Ready } else { ModelState::Missing });
        Ok(())
    }

    /// Stops the server now (app exit).
    pub fn shutdown(&self) {
        drop(lock(&self.server).take());
    }

    /// What the dictation thread calls. Never waits for the server to load: if it isn't running
    /// (or is being started or stopped right now), the transcript is pasted as it is.
    pub fn formatter(self: &Arc<Self>) -> Box<dyn Formatter> {
        Box::new(Shared(self.clone()))
    }
}

struct Shared(Arc<FormattingManager>);

impl Formatter for Shared {
    fn format(&mut self, text: &str) -> Option<String> {
        if !self.0.store.smart_formatting().unwrap_or(false) {
            return None;
        }
        let mut guard = self.0.server.try_lock().ok()?;
        guard.as_mut()?.format(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager() -> Arc<FormattingManager> {
        let store = Arc::new(Store::open_in_memory().unwrap());
        FormattingManager::new(store, PathBuf::from("no-such-server.exe"), Box::new(|_| {}))
    }

    #[test]
    fn formatter_is_none_until_server_runs() {
        let m = manager();
        assert_eq!(m.formatter().format("Type yes to confirm."), None);
    }

    #[test]
    fn starts_off() {
        let s = manager().status();
        assert!(!s.enabled);
        assert_eq!(s.size_bytes, model::MODEL_BYTES);
    }

    #[test]
    fn download_without_a_release_explains_why() {
        let m = manager();
        if model::RELEASE_URL.is_none() {
            m.start_download();
            assert!(matches!(m.status().model, ModelState::Error { .. }));
        }
    }
}
