pub mod asr;
pub mod audio;
pub mod commands;
pub mod errors;
pub mod foreground;
pub mod history;
pub mod hotkey;
pub mod paste;
pub mod pipeline;
pub mod store;

use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use asr::{default_model_dir, Device, ParakeetTranscriber};
use audio::MicRecorder;
use hotkey::{ChordOutput, HotkeyEvent};
use paste::Target;
use pipeline::{Dictation, MIN_PRESS};
use errors::{AppErrors, ErrorKind};
use store::{default_db_path, Store};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,transcribe_cpp=error")).init();

    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(AppErrors::default());
            let store = Arc::new(open_store(&handle));
            app.manage(store.clone());
            std::thread::Builder::new().name("utter-dictation".into()).spawn(move || {
                if let Err(e) = dictation_loop(handle.clone(), store) {
                    log::error!("dictation unavailable: {e:#}");
                    handle.state::<AppErrors>().report(&handle, ErrorKind::Dictation, format!("{e:#}"));
                }
            })?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::dictionary_list,
            commands::dictionary_add,
            commands::dictionary_remove,
            commands::app_errors
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Opens the local database. If that fails (disk full, permissions), Utter still dictates with an
/// in-memory store for this session and shows the error.
fn open_store(app: &AppHandle) -> Store {
    let path = default_db_path();
    Store::open(&path).unwrap_or_else(|e| {
        log::error!("could not open {}: {e:#}; dictionary will not be saved this session", path.display());
        app.state::<AppErrors>().report(app, ErrorKind::Storage, format!("{e:#}"));
        Store::open_in_memory().expect("in-memory SQLite")
    })
}

/// Owns the warm model and runs one dictation at a time, in the order hotkey events arrive.
/// The keyboard hook is only installed once everything it drives is ready.
fn dictation_loop(app: AppHandle, store: Arc<Store>) -> anyhow::Result<()> {
    let t0 = Instant::now();
    let transcriber = ParakeetTranscriber::load(&default_model_dir(), Device::Cpu)?;
    let mut dictation = Dictation::new(MicRecorder::new_default(), transcriber, paste::system_paster()?, MIN_PRESS);
    let events = app.clone();
    dictation.set_state_listener(Box::new(move |state| {
        let _ = events.emit("utter://state", state);
    }));
    dictation.set_vocabulary_source(Box::new(move || match store.words() {
        Ok(words) => words.into_iter().map(|w| w.word).collect(),
        Err(e) => {
            log::error!("reading dictionary failed ({e:#}); dictating without it");
            Vec::new()
        }
    }));

    let (tx, rx) = mpsc::channel::<HotkeyEvent>();
    hotkey::spawn_hook(tx)?;
    log::info!("ready in {} ms; hold Ctrl+Win to dictate", t0.elapsed().as_millis());

    loop {
        let event = match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => {
                dictation.on_tick();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        log::info!("hotkey: {:?}", event.output);
        match event.output {
            ChordOutput::PttDown => dictation.on_ptt_down(Target {
                process_name: foreground::process_name_of(event.foreground),
                window: event.foreground,
            }),
            ChordOutput::PttAbort => dictation.on_abort(),
            ChordOutput::PttUp => {
                if let Some(r) = dictation.on_ptt_up() {
                    log::info!(
                        "dictated {} chars | audio {} ms | asr {} ms | release->paste {} ms | {}",
                        r.text.chars().count(),
                        r.audio_ms,
                        r.asr_ms,
                        r.total_ms,
                        if r.pasted { "pasted" } else { "left on clipboard" }
                    );
                }
            }
            ChordOutput::InjectMaskKey => {}
        }
    }
}
