pub mod asr;
pub mod audio;
pub mod foreground;
pub mod hotkey;
pub mod paste;
pub mod pipeline;
pub mod store;

use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter};

use asr::{default_model_dir, Device, ParakeetTranscriber};
use audio::MicRecorder;
use hotkey::{ChordOutput, HotkeyEvent};
use paste::Target;
use pipeline::{Dictation, MIN_PRESS};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,ort=warn,transcribe_rs=warn")).init();

    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            std::thread::Builder::new().name("utter-dictation".into()).spawn(move || {
                if let Err(e) = dictation_loop(handle.clone()) {
                    log::error!("dictation unavailable: {e:#}");
                    let _ = handle.emit("utter://error", format!("{e:#}"));
                }
            })?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Owns the warm model and runs one dictation at a time, in the order hotkey events arrive.
/// The keyboard hook is only installed once everything it drives is ready.
fn dictation_loop(app: AppHandle) -> anyhow::Result<()> {
    let t0 = Instant::now();
    let transcriber = ParakeetTranscriber::load(&default_model_dir(), Device::Cpu)?;
    let mut dictation = Dictation::new(MicRecorder::new_default(), transcriber, paste::system_paster()?, MIN_PRESS);
    let events = app.clone();
    dictation.set_state_listener(Box::new(move |state| {
        let _ = events.emit("utter://state", state);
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
