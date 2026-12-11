//! Smart formatting's state, shared by Settings (switch, download) and the dictation thread.
//! Slow work (loading the model, downloading, stopping the server) happens on background threads,
//! so neither Settings nor a dictation ever waits on it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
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
    /// `model_present`: Retry should restart the model rather than download it again.
    Error { message: String, model_present: bool },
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
    /// Bumped on every start and stop, so a server that finishes loading after the user switched
    /// off (or on again) is discarded instead of running twice.
    generation: AtomicU64,
    /// Servers being started on background threads (each holds its process until it's ready).
    starting: AtomicUsize,
    notify: Notify,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn error(message: impl Into<String>) -> ModelState {
    ModelState::Error { message: message.into(), model_present: model::is_ready() }
}

fn idle() -> ModelState {
    if model::is_ready() { ModelState::Ready } else { ModelState::Missing }
}

impl FormattingManager {
    pub fn new(store: Arc<Store>, exe: PathBuf, notify: Notify) -> Arc<Self> {
        Arc::new(Self {
            store,
            exe,
            server: Mutex::new(None),
            state: Mutex::new(idle()),
            cancel: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            starting: AtomicUsize::new(0),
            notify,
        })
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

    fn downloading(&self) -> bool {
        matches!(*lock(&self.state), ModelState::Downloading { .. })
    }

    /// At app start: bring the server up if the user left smart formatting on, or finish getting
    /// the model if it was switched on before the download completed.
    pub fn resume(self: &Arc<Self>) {
        if self.store.smart_formatting().unwrap_or(false) {
            self.start_or_fetch();
        }
    }

    /// On: start the model, downloading it first if it isn't here yet (the server starts when the
    /// download finishes). Also how Retry restarts it. Off: stop it (a download keeps going).
    pub fn set_enabled(self: &Arc<Self>, on: bool) -> anyhow::Result<()> {
        self.store.set_smart_formatting(on)?;
        log::info!("formatting: {}", if on { "on" } else { "off" });
        if on {
            self.start_or_fetch();
        } else {
            self.stop_server();
        }
        Ok(())
    }

    fn start_or_fetch(self: &Arc<Self>) {
        if model::is_ready() {
            self.start_server();
        } else if model::RELEASE_URL.is_some() && std::env::var_os("UTTER_CLEANUP_MODEL").is_none_or(|p| p.is_empty()) {
            self.start_download();
        } else {
            (self.notify)(self.status());
        }
    }

    fn start_server(self: &Arc<Self>) {
        if lock(&self.server).is_some() || matches!(*lock(&self.state), ModelState::Starting) || self.downloading() {
            return;
        }
        let start_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.set_state(ModelState::Starting);
        let me = self.clone();
        self.starting.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let result = CleanupServer::start(&me.exe, &model::model_path());
            // Whatever happens next, this thread no longer holds a loading process once `result`
            // is stored or dropped below.
            let _done = StartingDone(&me.starting);
            // Switched off (or restarted) while it was loading: discard this one.
            if me.generation.load(Ordering::SeqCst) != start_gen || !me.store.smart_formatting().unwrap_or(false) {
                drop(result);
                return;
            }
            match result {
                Ok(server) => {
                    *lock(&me.server) = Some(server);
                    log::info!("formatting: model loaded in {} ms", started.elapsed().as_millis());
                    me.set_state(ModelState::Running);
                }
                Err(e) => {
                    log::error!("formatting: {e:#}");
                    me.set_state(error(format!("{e:#}")));
                }
            }
        });
    }

    /// Stops the server off the calling thread (a dictation may be mid-request). A download in
    /// progress carries on.
    fn stop_server(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        let server = lock(&self.server).take();
        if server.is_some() {
            std::thread::spawn(move || drop(server));
        }
        if !self.downloading() {
            self.set_state(idle());
        }
    }

    pub fn start_download(self: &Arc<Self>) {
        let Some(url) = model::RELEASE_URL else {
            self.set_state(error("The formatting model isn't published yet."));
            return;
        };
        if self.downloading() {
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
                Err(_) if me.cancel.load(Ordering::Relaxed) => me.set_state(idle()),
                Err(e) => {
                    log::error!("formatting: download failed: {e:#}");
                    me.set_state(error(format!("Download failed: {e:#}")));
                }
            }
        });
    }

    pub fn cancel_download(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Stops the model, then deletes the file (Windows won't delete a file the server has open).
    /// Runs in the background; the result arrives as a status event.
    pub fn remove_model(self: &Arc<Self>) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        let server = lock(&self.server).take();
        let me = self.clone();
        std::thread::spawn(move || {
            drop(server); // kills and waits for the process
            match model::remove() {
                Ok(()) => me.set_state(idle()),
                Err(e) => me.set_state(error(format!("Couldn't remove the model: {e:#}"))),
            }
        });
    }

    /// Stops the server now (app exit).
    pub fn shutdown(&self) {
        drop(lock(&self.server).take());
    }

    /// Stops the server and waits (up to `limit`) for one that's still loading to be discarded,
    /// so its files in the install folder are free. Before an update replaces them.
    pub fn shutdown_and_wait(&self, limit: std::time::Duration) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.shutdown();
        let deadline = std::time::Instant::now() + limit;
        while self.starting.load(Ordering::SeqCst) > 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // A server that finished loading just as we stopped waiting.
        self.shutdown();
    }

    /// The running server stopped on its own: forget it and say so.
    fn crashed(&self) {
        let server = lock(&self.server).take();
        if server.is_some() {
            log::error!("formatting: the model stopped unexpectedly");
            std::thread::spawn(move || drop(server));
            self.set_state(error("The formatting model stopped unexpectedly. Retry to restart it."));
        }
    }

    /// What the dictation thread calls. Never waits for the server to load: if it isn't running
    /// (or is being started or stopped right now), the transcript is pasted as it is.
    pub fn formatter(self: &Arc<Self>) -> Box<dyn Formatter> {
        Box::new(Shared(self.clone()))
    }
}

/// Counts a start thread out of `starting` when it's done with its process (stored or dropped).
struct StartingDone<'a>(&'a AtomicUsize);

impl Drop for StartingDone<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Shared(Arc<FormattingManager>);

impl Formatter for Shared {
    fn format(&mut self, text: &str) -> Option<String> {
        if !self.0.store.smart_formatting().unwrap_or(false) {
            return None;
        }
        let (answer, dead) = {
            let mut guard = self.0.server.try_lock().ok()?;
            let server = guard.as_mut()?;
            let t = std::time::Instant::now();
            let answer = server.format(text);
            log::info!("formatting: model answered in {} ms ({})", t.elapsed().as_millis(), if answer.is_some() { "ok" } else { "no answer" });
            (answer, server.exited())
        };
        if dead {
            self.0.crashed();
        }
        answer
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

    #[test]
    fn switching_off_does_not_interrupt_a_download() {
        let m = manager();
        *lock(&m.state) = ModelState::Downloading { done: 5, total: 10 };
        m.set_enabled(false).unwrap();
        assert_eq!(m.status().model, ModelState::Downloading { done: 5, total: 10 });
    }

    #[test]
    fn errors_say_whether_the_model_is_there() {
        assert!(matches!(error("x"), ModelState::Error { model_present, .. } if model_present == model::is_ready()));
    }
}
