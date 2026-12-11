pub mod autostart;
pub mod asr;
pub mod audio;
pub mod commands;
pub mod copy_card;
pub mod download;
pub mod corrections;
pub mod engine;
pub mod errors;
pub mod eval;
pub mod fillers;
pub mod foreground;
pub mod formatting;
pub mod updates;
pub mod history;
pub mod indicator;
pub mod insights;
pub mod hotkey;
pub mod paste;
pub mod pipeline;
pub mod snippets;
pub mod speech_model;
pub mod store;
pub mod style;
pub mod theme;
pub mod tray;
pub mod window_frame;

use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use asr::{default_model_dir, Device, ParakeetTranscriber};
use audio::{FileRecorder, LevelMeter, MicRecorder, Recorder};
use hotkey::{ChordOutput, HotkeyEvent};
use paste::Target;
use pipeline::{Dictation, DictationResult, MIN_PRESS};
use snippets::Snippet;
use corrections::{Declined, Suggestions, WatchRequest, Watcher, MAX_CHECK_SAMPLES};
use engine::{Engine, Work};
use errors::{AppErrors, ErrorKind};
use store::{audio_dir, default_db_path, HistoryEntry, Store};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,transcribe_cpp=error")).init();

    let mut builder = tauri::Builder::default()
        // Utter uses no raw device events. Left on (tao's default), Windows stops calling Utter's
        // own keyboard hook while an Utter window has focus, so no shortcut works there and the
        // Shortcuts dialog never hears the keys it's recording.
        .device_event_filter(tauri::DeviceEventFilter::Always);
    // One Utter at a time (two would both hook the keyboard). Opening it again brings the running
    // one's window forward, also out of the tray. Registered first, as the plugin requires. A test
    // copy with its own data folder is allowed alongside.
    if !autostart::isolated() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main(app)));
    }
    builder
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(AppErrors::default());
            let store = Arc::new(open_store(&handle));
            // Without a tray icon (Windows refused it), Utter behaves as it did before it had one:
            // the window always opens, and closing it quits.
            if let Err(e) = tray::create(&handle) {
                log::warn!("tray: no tray icon ({e:#}); closing the window will quit Utter");
            }
            let in_tray = autostart::launched_at_login(std::env::args()) && tray::present(&handle);
            app.manage(tray::StartsInTray(in_tray));
            // Start with Windows is on by default. A failure only costs the default; Settings can still turn it on.
            if let Err(e) = autostart::on_start(&autostart::RunKey, autostart::installed()) {
                log::warn!("autostart: couldn't update the sign-in entry: {e:#}");
            }
            // The main window starts hidden so neither its Windows border nor the wrong theme
            // colour ever paints. The page shows it once the theme's colours are applied; this
            // timer is the fallback if that never happens. Started by Windows at sign-in, it
            // stays hidden until the user opens it from the tray.
            if let Some(main) = app.get_webview_window("main") {
                window_frame::hide_border(&main, theme::page_color(&store.theme()));
                apply_window_theme(&handle, &store.theme());
                if !in_tray {
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(2500));
                        // Hidden because the user already closed it to the tray: leave it there.
                        if !main.is_visible().unwrap_or(true) && !tray::closed_to_tray() {
                            log::warn!("window: page didn't show itself; showing it anyway");
                            let _ = main.show();
                        }
                    });
                }
            }
            app.manage(store.clone());
            // Smart formatting (optional cleanup model): off unless the user turned it on.
            let events = handle.clone();
            let formatting = formatting::manager::FormattingManager::new(
                store.clone(),
                formatting::client::server_exe(&app.path().resource_dir().unwrap_or_default()),
                Box::new(move |status| {
                    let _ = events.emit("utter://formatting", status);
                }),
            );
            app.manage(formatting.clone());
            formatting.resume();
            let formatter = formatting.formatter();
            // The speech model: downloaded on the first run, from Utter's own release.
            let events = handle.clone();
            let speech = speech_model::SpeechModel::new(Box::new(move |state| {
                let _ = events.emit("utter://speech-model", state);
            }));
            app.manage(speech.clone());
            // On a CPU below the engine's floor, say so instead of crashing (and skip the download).
            let cpu = asr::cpu_supported();
            if let Err(why) = &cpu {
                log::error!("dictation unavailable: {why}");
                handle.state::<AppErrors>().report(&handle, ErrorKind::Dictation, why.clone());
            } else {
                speech.start_download();
            }
            let (work_tx, work_rx) = mpsc::channel::<Work>();
            let engine = Engine::new(work_tx.clone());
            app.manage(engine.clone());
            let declined = Declined::default();
            app.manage(Suggestions::new(declined.clone()));
            corrections::suggest::create_window(&handle)?;
            app.manage(copy_card::CopyCards::default());
            copy_card::create_window(&handle)?;
            indicator::create_window(&handle)?;
            let prompt = handle.clone();
            let watcher = Watcher::spawn(engine, store.clone(), declined, Box::new(move |s| corrections::suggest::offer(&prompt, s)))?;
            std::thread::Builder::new().name("utter-dictation".into()).spawn(move || {
                if cpu.is_err() {
                    return;
                }
                speech.wait_ready();
                if let Err(e) = dictation_loop(handle.clone(), store, watcher, formatter, work_tx, work_rx) {
                    log::error!("dictation unavailable: {e:#}");
                    handle.state::<AppErrors>().report(&handle, ErrorKind::Dictation, format!("{e:#}"));
                }
            })?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                // Closing the window (its X, Alt+F4, the taskbar) hides it; Utter keeps dictating
                // from the tray until "Quit Utter" there. Unless the user chose in Settings that
                // closing quits: then the window closes for real.
                tauri::WindowEvent::CloseRequested { api, .. } if tray::keeps_running_on_close(window.app_handle()) => {
                    api.prevent_close();
                    tray::close_to_tray(window);
                }
                // The prompt and indicator windows stay alive (hidden), so a main window that is
                // really gone must quit Utter.
                tauri::WindowEvent::Destroyed => tray::quit(window.app_handle()),
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::dictionary_list,
            commands::dictionary_add,
            commands::dictionary_remove,
            commands::snippets_list,
            commands::snippets_add,
            commands::snippets_update,
            commands::snippets_remove,
            commands::app_errors,
            commands::history_list,
            commands::history_stats,
            commands::insights_get,
            commands::history_delete,
            commands::history_fix_word,
            commands::history_set_corrected,
            commands::history_set_testing,
            commands::history_retry,
            commands::settings_get,
            commands::settings_set_save_audio,
            commands::settings_set_learn_corrections,
            commands::settings_set_mic,
            commands::settings_set_show_indicator,
            commands::settings_set_close_to_tray,
            commands::tray_notice_ready,
            commands::tray_notice_close,
            commands::autostart_get,
            commands::autostart_set,
            commands::stays_in_tray,
            commands::settings_set_remove_fillers,
            commands::update_check,
            commands::update_install,
            commands::update_open_notes,
            commands::mic_list,
            commands::theme_get,
            commands::theme_set,
            commands::speech_model_status,
            commands::speech_model_download,
            commands::formatting_status,
            commands::formatting_set_enabled,
            commands::formatting_download,
            commands::formatting_cancel_download,
            commands::formatting_remove,
            commands::style_get,
            commands::style_set,
            commands::shortcuts_get,
            commands::shortcut_capture,
            commands::shortcut_capture_cancel,
            commands::shortcut_reset,
            commands::copy_card_current,
            commands::copy_card_copy,
            commands::copy_card_close,
            commands::suggestion_current,
            commands::suggestion_accept,
            commands::suggestion_dismiss
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        // However Utter ends (Quit in the tray, its window closed for good, an update, Windows
        // signing out, the installer asking it to stop), stop what it started first.
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                log::info!("quitting");
                if let Some(fm) = app.try_state::<Arc<formatting::manager::FormattingManager>>() {
                    fm.shutdown();
                }
                if let Some(speech) = app.try_state::<Arc<speech_model::SpeechModel>>() {
                    speech.cancel();
                }
            }
        });
}

/// The theme's page colour on the main window's frame strip and background (seen before the page
/// paints and while resizing).
pub(crate) fn apply_window_theme(app: &AppHandle, theme: &theme::Theme) {
    let page = theme::page_color(theme);
    if let Some(main) = app.get_webview_window("main") {
        window_frame::set_caption(&main, page);
        let _ = main.set_background_color(Some(tauri::window::Color(page.0, page.1, page.2, 255)));
    }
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
fn dictation_loop(
    app: AppHandle,
    store: Arc<Store>,
    watcher: Watcher,
    formatter: Box<dyn pipeline::Formatter>,
    work_tx: Sender<Work>,
    work: Receiver<Work>,
) -> anyhow::Result<()> {
    let t0 = Instant::now();
    let transcriber = ParakeetTranscriber::load(&default_model_dir(), Device::Cpu)?;
    let mic_store = store.clone();
    // Test-only: a script names a WAV file to use instead of the microphone.
    let test_audio = std::env::var("UTTER_TEST_AUDIO").ok().filter(|p| !p.is_empty());
    let (recorder, meter): (Box<dyn Recorder>, LevelMeter) = match &test_audio {
        Some(path) => {
            log::warn!("TEST MODE: audio comes from {path}; scripted key presses are accepted");
            (Box::new(FileRecorder::new(path.into())), LevelMeter::default())
        }
        None => {
            let mic = MicRecorder::new(Box::new(move || mic_store.mic_device().unwrap_or(None)));
            let meter = mic.meter();
            (Box::new(mic), meter)
        }
    };
    let indicator = indicator::Indicator::spawn(app.clone(), store.clone(), meter)?;
    // COM for the paster's text box check (UI Automation).
    if !corrections::uia::init_thread() {
        log::warn!("dictation: COM init failed; pasting without a text box check");
    }
    let mut dictation = Dictation::new(recorder, transcriber, paste::system_paster()?, MIN_PRESS);
    let events = app.clone();
    dictation.set_state_listener(Box::new(move |state| {
        let _ = events.emit("utter://state", state);
        indicator.on_state(state);
    }));
    let vocab_store = store.clone();
    dictation.set_vocabulary_source(Box::new(move || dictionary_words(&vocab_store)));
    let snippet_store = store.clone();
    dictation.set_snippet_source(Box::new(move || saved_snippets(&snippet_store)));
    let filler_store = store.clone();
    dictation.set_cleaner(Box::new(move |text| {
        if filler_store.remove_fillers().unwrap_or(true) { fillers::remove(text) } else { text.to_string() }
    }));
    dictation.set_formatter(formatter);
    let style_store = store.clone();
    dictation.set_styler(Box::new(move |text, target| styled(&style_store, text, target)));

    let (hotkey_tx, hotkey_rx) = mpsc::channel::<HotkeyEvent>();
    std::thread::Builder::new().name("utter-hotkey-forward".into()).spawn(move || {
        for event in hotkey_rx {
            if work_tx.send(Work::Hotkey(event)).is_err() {
                return;
            }
        }
    })?;
    hotkey::spawn_hook(hotkey_tx, store.shortcuts(), test_audio.is_some())?;
    log::info!("ready in {} ms; hold {} to dictate", t0.elapsed().as_millis(), store.shortcuts().push_to_talk.labels().join("+"));

    let audio_dir = audio_dir();
    // Purge runs only on this thread, the only one that records (see history::purge_audio).
    let mut last_purge = Instant::now();
    purge(&app, &store, &audio_dir);

    loop {
        let item = match work.recv_timeout(Duration::from_secs(1)) {
            Ok(item) => item,
            Err(RecvTimeoutError::Timeout) => {
                dictation.on_tick();
                if last_purge.elapsed() >= PURGE_EVERY {
                    last_purge = Instant::now();
                    purge(&app, &store, &audio_dir);
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        let event = match item {
            Work::Hotkey(event) => event,
            Work::Retranscribe { samples, extra_vocabulary, reply } => {
                let started = Instant::now();
                let mut vocabulary = dictionary_words(&store);
                for w in extra_vocabulary {
                    if !vocabulary.iter().any(|v| v.eq_ignore_ascii_case(&w)) {
                        vocabulary.push(w);
                    }
                }
                let result = dictation.retranscribe(&samples, &vocabulary);
                log::info!("retry: {} ms of audio in {} ms ({})", samples.len() as u64 * 1000 / 16_000, started.elapsed().as_millis(), if result.is_ok() { "ok" } else { "refused or failed" });
                let _ = reply.send(result);
                continue;
            }
        };
        log::info!("hotkey: {:?}", event.output);
        match event.output {
            ChordOutput::PttDown => dictation.on_ptt_down_at(
                Target { process_name: foreground::process_name_of(event.foreground), window: event.foreground },
                event.at,
            ),
            ChordOutput::PttAbort => dictation.on_abort(),
            ChordOutput::PttUp => {
                let result = dictation.on_ptt_up();
                log::debug!("step: dictation returned ({})", if result.is_some() { "a result" } else { "nothing" });
                if let Some(r) = result {
                    log::info!(
                        "dictated {} chars | audio {} ms | asr {} ms | release->paste {} ms | {:?} | formatting {:?}",
                        r.text.chars().count(),
                        r.audio_ms,
                        r.asr_ms,
                        r.total_ms,
                        r.paste,
                        r.formatted
                    );
                    if let Some(reason) = copy_card::Reason::for_outcome(r.paste) {
                        copy_card::show(&app, &r.text, reason);
                    }
                    let entry = record_history(&app, &store, &audio_dir, &r);
                    watch_for_corrections(&watcher, entry.as_ref(), r);
                }
            }
            ChordOutput::LockHandsFree => {}
            ChordOutput::PasteLast => paste_last(&app, &store, &mut dictation, event.foreground),
            ChordOutput::InjectMaskKey | ChordOutput::CaptureUpdate(_) | ChordOutput::CaptureDone(_) | ChordOutput::CaptureCancelled => {}
        }
    }
}

const PURGE_EVERY: Duration = Duration::from_secs(60 * 60);

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn dictionary_words(store: &Store) -> Vec<String> {
    match store.words() {
        Ok(words) => words.into_iter().map(|w| w.word).collect(),
        Err(e) => {
            log::error!("reading dictionary failed ({e:#}); dictating without it");
            Vec::new()
        }
    }
}

/// Paste last transcript: the most recent dictation again (the user's fixed version if they edited
/// it), into the app in front, with a snippet's formatting if the snippet is still the same. No text box there: the copy card.
fn paste_last<R: audio::Recorder, T: asr::Transcriber, P: paste::Paster>(
    app: &AppHandle,
    store: &Store,
    dictation: &mut Dictation<R, T, P>,
    window: isize,
) {
    let last = match store.history(None, 1) {
        Ok(mut h) if !h.is_empty() => h.remove(0),
        Ok(_) => {
            log::info!("paste last: no dictations yet");
            return;
        }
        Err(e) => {
            log::error!("paste last: reading history failed: {e:#}");
            return;
        }
    };
    let spoken = if last.snippet { store.spoken(last.id).unwrap_or_default() } else { None };
    let text = last.corrected.unwrap_or(last.text);
    let payload = pipeline::replay(spoken.as_deref(), &saved_snippets(store), &text);
    let target = Target { process_name: foreground::process_name_of(window), window };
    match dictation.paste_again(&payload, &target) {
        Ok(outcome) => {
            log::info!("paste last: {outcome:?}");
            if let Some(reason) = copy_card::Reason::for_outcome(outcome) {
                copy_card::show(app, &text, reason);
            }
        }
        Err(e) => log::warn!("paste last: {e:#}"),
    }
}

fn saved_snippets(store: &Store) -> Vec<Snippet> {
    store.snippets().unwrap_or_else(|e| {
        log::error!("reading snippets failed ({e:#}); dictating without them");
        Vec::new()
    })
}

/// Applies the user's Style for the kind of app the text is going into.
fn styled(store: &Store, text: &str, target: &Target) -> String {
    let title = foreground::window_title(target.window);
    let category = style::categorize(target.process_name.as_deref(), title.as_deref());
    let tone = store.styles().tone(category);
    if tone != style::Tone::Formal {
        log::info!("style: {category:?} app, {tone:?}");
    }
    style::apply(text, tone, &dictionary_words(store))
}

/// Adds a finished dictation to history (after the paste, so it never delays it) and tells the UI.
fn record_history(app: &AppHandle, store: &Store, audio_dir: &Path, r: &DictationResult) -> Option<HistoryEntry> {
    let finished = history::Finished { text: &r.text, app: r.app.as_deref(), audio_ms: r.audio_ms, asr_ms: r.asr_ms, pasted: r.pasted, spoken: r.spoken.as_deref(), samples: &r.samples };
    match history::record(store, audio_dir, &finished, unix_now()) {
        Ok(entry) => {
            log::info!("history: recorded #{} ({} words, audio saved: {})", entry.id, entry.words, if entry.has_audio { "yes" } else { "no" });
            let _ = app.emit("utter://dictation", &entry);
            Some(entry)
        }
        Err(e) => {
            log::error!("history: could not record dictation: {e:#}");
            app.state::<AppErrors>().report(app, ErrorKind::Storage, format!("{e:#}"));
            None
        }
    }
}

/// Watches the text just pasted for a word the user fixes. Only for real pastes (not text left on
/// the clipboard) of dictations short enough to re-check quickly.
fn watch_for_corrections(watcher: &Watcher, entry: Option<&HistoryEntry>, r: DictationResult) {
    let (Some(entry), Some(target_pid)) = (entry, foreground::process_id_of(r.window)) else { return };
    // A snippet fired: the pasted text is not what was said, so there is nothing to compare.
    if r.spoken.is_some() || !r.pasted || r.samples.len() > MAX_CHECK_SAMPLES {
        return;
    }
    watcher.watch(WatchRequest { dictation_id: entry.id, pasted: r.text, target_pid, samples: Arc::new(r.samples) });
}

fn purge(app: &AppHandle, store: &Store, audio_dir: &Path) {
    match history::purge_audio(store, audio_dir, unix_now()) {
        Ok(0) => {}
        Ok(n) => log::info!("history: deleted {n} expired audio clip(s)"),
        Err(e) => {
            log::error!("history: audio cleanup failed: {e:#}");
            app.state::<AppErrors>().report(app, ErrorKind::Storage, format!("{e:#}"));
        }
    }
}
