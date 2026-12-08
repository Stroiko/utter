pub mod asr;
pub mod audio;
pub mod foreground;
pub mod hotkey;
pub mod paste;
pub mod pipeline;

use std::sync::mpsc;
use std::time::Instant;

use tauri::{AppHandle, Emitter};

use asr::{default_model_dir, Device, ParakeetTranscriber};
use audio::MicRecorder;
use hotkey::ChordOutput;
use pipeline::{Dictation, MIN_PRESS};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,ort=warn,transcribe_rs=warn")).init();

    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            let (tx, rx) = mpsc::channel::<ChordOutput>();
            hotkey::spawn_hook(tx)?;
            std::thread::Builder::new()
                .name("utter-dictation".into())
                .spawn(move || {
                    if let Err(e) = dictation_loop(rx, handle) {
                        log::error!("dictation stopped: {e:#}");
                    }
                })?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Owns the warm model and runs one dictation at a time, in the order hotkey events arrive.
fn dictation_loop(rx: mpsc::Receiver<ChordOutput>, app: AppHandle) -> anyhow::Result<()> {
    let t0 = Instant::now();
    let transcriber = ParakeetTranscriber::load(&default_model_dir(), Device::Cpu)?;
    log::info!("model ready in {} ms; hold Ctrl+Win to dictate", t0.elapsed().as_millis());

    let mut dictation = Dictation::new(MicRecorder::new_default()?, transcriber, paste::system_paster()?, MIN_PRESS);
    dictation.set_state_listener(Box::new(move |state| {
        let _ = app.emit("utter://state", state);
    }));

    for event in rx {
        match event {
            ChordOutput::PttDown => dictation.on_ptt_down(foreground::foreground_process_name()),
            ChordOutput::PttAbort => dictation.on_abort(),
            ChordOutput::PttUp => {
                if let Some(r) = dictation.on_ptt_up() {
                    log::info!(
                        "dictated {} chars | audio {} ms | asr {} ms | release->paste {} ms",
                        r.text.chars().count(),
                        r.audio_ms,
                        r.asr_ms,
                        r.total_ms
                    );
                }
            }
            ChordOutput::InjectMaskKey => {}
        }
    }
    Ok(())
}
