//! Tauri commands the UI calls. Errors go back as plain sentences for the UI to show.

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use serde::Serialize;

use crate::audio::wav;
use crate::corrections::{suggest, Suggestion, Suggestions};
use crate::engine::Engine;
use crate::errors::{AppError, AppErrors};
use crate::history::{self, Stats};
use crate::snippets::{Doc, NewSnippet, Snippet};
use crate::store::{audio_dir, DictionaryWord, HistoryEntry, Store, WordSource};

type Db<'a> = State<'a, Arc<Store>>;

#[tauri::command]
pub fn dictionary_list(db: Db) -> Result<Vec<DictionaryWord>, String> {
    db.words().map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn dictionary_add(db: Db, word: String) -> Result<Vec<DictionaryWord>, String> {
    db.add_word(&word, WordSource::Manual).map_err(|e| format!("{e:#}"))?;
    let words = dictionary_list(db)?;
    log::info!("dictionary: word added ({} total)", words.len());
    Ok(words)
}

#[tauri::command]
pub fn dictionary_remove(db: Db, word: String) -> Result<Vec<DictionaryWord>, String> {
    db.remove_word(&word).map_err(|e| format!("{e:#}"))?;
    dictionary_list(db)
}

/// Errors reported before the UI could listen for them (e.g. at startup).
#[tauri::command]
pub fn app_errors(errors: State<AppErrors>) -> Vec<AppError> {
    errors.list()
}

// ---- History (Home page) ----

const HISTORY_LIMIT: u32 = 200;

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn err(e: anyhow::Error) -> String {
    format!("{e:#}")
}

#[tauri::command]
pub fn history_list(db: Db, search: Option<String>) -> Result<Vec<HistoryEntry>, String> {
    db.history(search.as_deref(), HISTORY_LIMIT).map_err(err)
}

/// `tz_offset_min`: minutes east of UTC (the UI sends `-new Date().getTimezoneOffset()`).
#[tauri::command]
pub fn history_stats(db: Db, tz_offset_min: i32) -> Result<Stats, String> {
    db.stats(unix_now(), tz_offset_min).map_err(err)
}

/// Everything on the Insights page. `tz_offset_min` as for `history_stats`.
#[tauri::command]
pub fn insights_get(db: Db, tz_offset_min: i32) -> Result<crate::insights::Insights, String> {
    let rows = db.insight_rows().map_err(err)?;
    let dictionary = db.dictionary_count().map_err(err)?;
    Ok(crate::insights::compute(&rows, dictionary, unix_now(), tz_offset_min))
}

#[tauri::command]
pub fn history_delete(db: Db, id: i64) -> Result<(), String> {
    history::delete(&db, &audio_dir(), id).map_err(err)?;
    log::info!("history: deleted #{id}");
    Ok(())
}

#[tauri::command]
pub fn history_fix_word(db: Db, id: i64, index: usize, replacement: String) -> Result<HistoryEntry, String> {
    let e = history::fix_word(&db, id, index, &replacement).map_err(err)?;
    log::info!("history: fixed a word in #{id}; added to dictionary");
    Ok(e)
}

#[tauri::command]
pub fn history_set_corrected(db: Db, id: i64, text: String) -> Result<HistoryEntry, String> {
    history::set_corrected_text(&db, id, &text).map_err(err)
}

#[tauri::command]
pub fn history_set_testing(db: Db, id: i64, on: bool, reference: Option<String>) -> Result<HistoryEntry, String> {
    let e = history::mark_for_testing(&db, id, on, reference.as_deref()).map_err(err)?;
    log::info!("history: #{id} {} for testing", if on { "marked" } else { "unmarked" });
    Ok(e)
}

/// Re-transcribes a dictation's saved audio with the current dictionary. Runs off the UI thread.
#[tauri::command(async)]
pub fn history_retry(db: Db, engine: State<Engine>, id: i64) -> Result<String, String> {
    if db.dictation(id).map_err(err)?.is_some_and(|e| e.snippet) {
        return Err(history::SNIPPET_ROW.to_string());
    }
    let file = db.audio_file(id).map_err(err)?.ok_or("No saved audio for this dictation")?;
    let samples = wav::read_16k_mono(&audio_dir().join(file)).map_err(err)?;
    engine.retranscribe(samples).map_err(err)
}

// ---- Settings ----

#[derive(Serialize)]
pub struct Settings {
    pub save_audio: bool,
    pub learn_corrections: bool,
    /// `None`: the Windows default microphone. An endpoint ID.
    pub mic_device: Option<String>,
    /// The picked mic's name, shown while it's unplugged.
    pub mic_device_name: Option<String>,
    pub show_indicator: bool,
    pub remove_fillers: bool,
    /// Closing the window keeps Utter running in the tray (off: it quits).
    pub close_to_tray: bool,
}

#[tauri::command]
pub fn settings_get(db: Db) -> Result<Settings, String> {
    Ok(Settings {
        save_audio: db.save_audio().map_err(err)?,
        learn_corrections: db.learn_corrections().map_err(err)?,
        mic_device: db.mic_device().map_err(err)?,
        mic_device_name: db.mic_device_name().map_err(err)?,
        show_indicator: db.show_indicator().map_err(err)?,
        remove_fillers: db.remove_fillers().map_err(err)?,
        close_to_tray: db.close_to_tray().map_err(err)?,
    })
}

/// Picks the microphone by endpoint ID (`None` = the Windows default). Applies from the next
/// dictation.
#[tauri::command]
pub fn settings_set_mic(db: Db, id: Option<String>, name: Option<String>) -> Result<Settings, String> {
    let mic = id.as_deref().map(|id| (id, name.as_deref().unwrap_or("")));
    db.set_mic_device(mic).map_err(err)?;
    log::info!("settings: microphone {}", if mic.is_some() { "chosen" } else { "set to the Windows default" });
    settings_get(db)
}

#[tauri::command]
pub fn settings_set_show_indicator(db: Db, on: bool) -> Result<Settings, String> {
    db.set_show_indicator(on).map_err(err)?;
    settings_get(db)
}

/// Applies from the next dictation.
#[tauri::command]
pub fn settings_set_remove_fillers(db: Db, on: bool) -> Result<Settings, String> {
    db.set_remove_fillers(on).map_err(err)?;
    log::info!("settings: remove filler words {}", if on { "on" } else { "off" });
    settings_get(db)
}

/// Applies from the next time the window is closed.
#[tauri::command]
pub fn settings_set_close_to_tray(db: Db, on: bool) -> Result<Settings, String> {
    db.set_close_to_tray(on).map_err(err)?;
    log::info!("settings: closing the window {}", if on { "keeps Utter in the tray" } else { "quits Utter" });
    settings_get(db)
}

#[derive(Serialize)]
pub struct Mics {
    pub devices: Vec<crate::audio::MicInfo>,
    /// The Windows default.
    pub default: Option<crate::audio::MicInfo>,
}

/// The microphones Windows knows about. Enumerating can be slow (Bluetooth), so it runs off the
/// async runtime's threads.
#[tauri::command]
pub async fn mic_list() -> Result<Mics, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let (devices, default) = crate::audio::input_devices();
        Mics { devices, default }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Off stops watching pasted text, including a watch already running.
#[tauri::command]
pub fn settings_set_learn_corrections(db: Db, on: bool) -> Result<Settings, String> {
    db.set_learn_corrections(on).map_err(err)?;
    log::info!("settings: learn from corrections {}", if on { "on" } else { "off" });
    settings_get(db)
}

/// Turning audio saving off deletes every saved clip not marked for testing.
#[tauri::command]
pub fn settings_set_save_audio(db: Db, on: bool) -> Result<Settings, String> {
    if on {
        db.set_save_audio(true).map_err(err)?;
    } else {
        let n = history::turn_off_audio(&db, &audio_dir()).map_err(err)?;
        log::info!("settings: audio saving off; deleted {n} clip(s)");
    }
    settings_get(db)
}

/// The suggestion on show (the prompt window asks when it loads, in case it missed the event).
#[tauri::command]
pub fn suggestion_current(suggestions: State<Suggestions>) -> Option<Suggestion> {
    suggestions.showing()
}

/// "Add": the word goes into the dictionary and the dictation's text gets the fix. On an error the
/// prompt stays up to show it, unless the suggestion is gone anyway.
#[tauri::command]
pub fn suggestion_accept(app: AppHandle, db: Db, suggestions: State<Suggestions>, id: u64) -> Result<(), String> {
    let result = suggestions.accept(&db, id);
    if result.is_ok() || suggestions.showing().is_none() {
        suggest::hide(&app);
    }
    result.map_err(err)?;
    log::info!("corrections: suggestion #{id} added to the dictionary");
    let _ = app.emit("utter://dictionary-changed", ());
    Ok(())
}

/// "Not now": the word isn't offered again this session. A newer prompt that replaced this one
/// stays up.
#[tauri::command]
pub fn suggestion_dismiss(app: AppHandle, suggestions: State<Suggestions>, id: u64) {
    if suggestions.dismiss(id).is_some() {
        suggest::hide(&app);
        log::info!("corrections: suggestion #{id} declined");
    }
}

#[derive(Serialize)]
pub struct ThemeState {
    pub theme: crate::theme::Theme,
    /// CSS custom properties for the windows to apply.
    pub tokens: crate::theme::Tokens,
    pub presets: Vec<crate::theme::PresetInfo>,
}

fn theme_state(theme: crate::theme::Theme) -> ThemeState {
    let tokens = crate::theme::tokens(&theme);
    ThemeState { theme, tokens, presets: crate::theme::presets() }
}

#[tauri::command]
pub fn theme_get(db: Db) -> ThemeState {
    theme_state(db.theme())
}

/// Saves and applies a theme: the window frame and background now, and every window's colours
/// through `utter://theme`.
#[tauri::command]
pub fn theme_set(app: AppHandle, db: Db, theme: crate::theme::Theme) -> Result<ThemeState, String> {
    if !crate::theme::is_valid(&theme) {
        return Err("That theme couldn't be used. Pick another one.".into());
    }
    db.set_theme(&theme).map_err(err)?;
    let state = theme_state(theme);
    crate::apply_window_theme(&app, &state.theme);
    let _ = app.emit("utter://theme", &state.tokens);
    log::info!("settings: theme changed");
    Ok(state)
}

type Formatting<'a> = State<'a, Arc<crate::formatting::manager::FormattingManager>>;

#[tauri::command(async)]
pub fn formatting_status(fm: Formatting) -> crate::formatting::manager::FormattingStatus {
    fm.status()
}

/// Turning it on starts the model (if downloaded) in the background; off stops it.
#[tauri::command(async)]
pub fn formatting_set_enabled(fm: Formatting, on: bool) -> Result<crate::formatting::manager::FormattingStatus, String> {
    fm.inner().set_enabled(on).map_err(err)?;
    Ok(fm.status())
}

/// Starts downloading the model; progress arrives as utter://formatting events.
#[tauri::command(async)]
pub fn formatting_download(fm: Formatting) -> crate::formatting::manager::FormattingStatus {
    fm.inner().start_download();
    fm.status()
}

/// The speech model: ready, missing, downloading (first run), or a failed download.
#[tauri::command]
pub fn speech_model_status(speech: State<'_, Arc<crate::speech_model::SpeechModel>>) -> crate::speech_model::SpeechModelState {
    speech.state()
}

/// Retries the speech model download after a failure.
#[tauri::command]
pub fn speech_model_download(speech: State<'_, Arc<crate::speech_model::SpeechModel>>) -> crate::speech_model::SpeechModelState {
    speech.start_download();
    speech.state()
}

#[tauri::command(async)]
pub fn formatting_cancel_download(fm: Formatting) {
    fm.cancel_download();
}

/// Stops the model and deletes the downloaded file.
#[tauri::command(async)]
pub fn formatting_remove(fm: Formatting) -> crate::formatting::manager::FormattingStatus {
    fm.inner().remove_model();
    fm.status()
}

// ---- Style ----

#[tauri::command]
pub fn style_get(db: Db) -> crate::style::Styles {
    db.styles()
}

/// Sets the tone for one kind of app. Applies from the next dictation.
#[tauri::command]
pub fn style_set(db: Db, category: crate::style::Category, tone: crate::style::Tone) -> Result<crate::style::Styles, String> {
    let mut styles = db.styles();
    styles.set(category, tone).map_err(err)?;
    db.set_styles(&styles).map_err(err)?;
    log::info!("style: {category:?} set to {tone:?}");
    Ok(styles)
}

// ---- Copy card (a dictation that couldn't be pasted) ----

#[tauri::command]
pub fn copy_card_current(cards: State<crate::copy_card::CopyCards>) -> Option<crate::copy_card::Card> {
    cards.showing()
}

/// Copies the card's text to the clipboard. The card stays up; the page hides it after a moment.
#[tauri::command]
pub fn copy_card_copy(cards: State<crate::copy_card::CopyCards>, id: u64) -> Result<(), String> {
    let text = cards.text_of(id).ok_or("That dictation is no longer showing")?;
    crate::copy_card::copy_to_clipboard(&text).map_err(err)
}

#[tauri::command]
pub fn copy_card_close(app: AppHandle, cards: State<crate::copy_card::CopyCards>, id: u64) {
    if cards.close(id) {
        crate::copy_card::hide(&app);
    }
}

// ---- Shortcuts ----

#[derive(Serialize)]
pub struct ShortcutInfo {
    pub id: crate::hotkey::ShortcutId,
    pub name: &'static str,
    /// Key names, e.g. ["Ctrl", "Win"].
    pub keys: Vec<String>,
    pub is_default: bool,
}

fn shortcut_infos(s: &crate::hotkey::Shortcuts) -> Vec<ShortcutInfo> {
    use crate::hotkey::{shortcut::name, ShortcutId::*, Shortcuts};
    let defaults = Shortcuts::default();
    [PushToTalk, HandsFree, PasteLast]
        .into_iter()
        .map(|id| ShortcutInfo { id, name: name(id), keys: s.get(id).labels(), is_default: s.get(id) == defaults.get(id) })
        .collect()
}

#[tauri::command]
pub fn shortcuts_get(db: Db) -> Vec<ShortcutInfo> {
    shortcut_infos(&db.shortcuts())
}

#[derive(Serialize)]
pub struct CaptureResult {
    /// "saved", "refused" (see `message`) or "cancelled".
    pub status: &'static str,
    pub message: Option<String>,
    /// The keys that were pressed (also for a refused shortcut, to show what was tried).
    pub keys: Vec<String>,
    pub shortcuts: Vec<ShortcutInfo>,
}

/// How long the dialog waits for keys before giving up (all keys are hidden from Windows meanwhile).
const CAPTURE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Records a new shortcut for `id`: every key pressed is hidden from Windows and reported as
/// `utter://shortcut-keys` events until all keys are let go. Then it's checked and saved.
#[tauri::command(async)]
pub fn shortcut_capture(app: AppHandle, db: Db, id: crate::hotkey::ShortcutId) -> Result<CaptureResult, String> {
    use crate::hotkey::ChordOutput;
    let (tx, rx) = std::sync::mpsc::channel();
    crate::hotkey::start_capture(tx).map_err(err)?;
    let deadline = std::time::Instant::now() + CAPTURE_TIMEOUT;
    let done = loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left) {
            Ok(ChordOutput::CaptureUpdate(c)) => {
                let _ = app.emit("utter://shortcut-keys", c.labels());
            }
            Ok(ChordOutput::CaptureDone(c)) => break Some(c),
            Ok(_) | Err(_) => break None,
        }
    };
    crate::hotkey::cancel_capture();
    let mut shortcuts = db.shortcuts();
    let Some(combo) = done else {
        return Ok(CaptureResult { status: "cancelled", message: None, keys: vec![], shortcuts: shortcut_infos(&shortcuts) });
    };
    if let Err(message) = shortcuts.set(id, combo) {
        return Ok(CaptureResult { status: "refused", message: Some(message), keys: combo.labels(), shortcuts: shortcut_infos(&shortcuts) });
    }
    db.set_shortcuts(&shortcuts).map_err(err)?;
    crate::hotkey::set_shortcuts(shortcuts);
    log::info!("shortcuts: {:?} set to {}", id, combo.labels().join("+"));
    Ok(CaptureResult { status: "saved", message: None, keys: combo.labels(), shortcuts: shortcut_infos(&shortcuts) })
}

/// Stops recording a shortcut (the dialog was closed); the waiting `shortcut_capture` returns "cancelled".
#[tauri::command]
pub fn shortcut_capture_cancel() {
    crate::hotkey::cancel_capture();
}

#[tauri::command]
pub fn shortcut_reset(db: Db, id: crate::hotkey::ShortcutId) -> Result<Vec<ShortcutInfo>, String> {
    let mut shortcuts = db.shortcuts();
    let default = crate::hotkey::Shortcuts::default().get(id);
    if let Err(e) = shortcuts.set(id, default) {
        // The default clashes with another changed shortcut: reset all of them.
        log::info!("shortcuts: resetting all ({e})");
        shortcuts = crate::hotkey::Shortcuts::default();
    }
    db.set_shortcuts(&shortcuts).map_err(err)?;
    crate::hotkey::set_shortcuts(shortcuts);
    Ok(shortcut_infos(&shortcuts))
}

// ---- Snippets ----

const PREVIEW_LEN: usize = 120;

/// A snippet as the Snippets page shows it: the document plus a one-line preview.
#[derive(Serialize)]
pub struct SnippetView {
    pub id: i64,
    pub trigger: String,
    pub doc: Doc,
    pub preview: String,
    pub formatted: bool,
}

fn snippet_view(s: Snippet) -> SnippetView {
    let mut preview = String::new();
    let mut in_break = false;
    for c in s.doc.plain().chars() {
        if c == '\n' || c == '\r' {
            in_break = true;
            continue;
        }
        if in_break {
            preview.push(' ');
            in_break = false;
        }
        preview.push(c);
    }
    if in_break {
        preview.push(' ');
    }
    let preview = preview.chars().take(PREVIEW_LEN).collect();
    SnippetView { id: s.id, trigger: s.trigger, formatted: s.doc.is_formatted(), doc: s.doc, preview }
}

fn parse_doc(doc: serde_json::Value) -> Result<Doc, String> {
    serde_json::from_value::<Doc>(doc).map_err(|_| "This expansion has formatting Utter doesn't support.".to_string())
}

#[tauri::command]
pub fn snippets_list(db: Db) -> Result<Vec<SnippetView>, String> {
    Ok(db.snippets().map_err(err)?.into_iter().map(snippet_view).collect())
}

#[tauri::command]
pub fn snippets_add(db: Db, trigger: String, doc: serde_json::Value) -> Result<Vec<SnippetView>, String> {
    let new = NewSnippet::new(&trigger, parse_doc(doc)?).map_err(err)?;
    db.add_snippet(&new).map_err(err)?;
    let list = snippets_list(db)?;
    log::info!("snippets: added ({} total)", list.len());
    Ok(list)
}

#[tauri::command]
pub fn snippets_update(db: Db, id: i64, trigger: String, doc: serde_json::Value) -> Result<Vec<SnippetView>, String> {
    let new = NewSnippet::new(&trigger, parse_doc(doc)?).map_err(err)?;
    db.update_snippet(id, &new).map_err(err)?;
    log::info!("snippets: edited #{id}");
    snippets_list(db)
}

#[tauri::command]
pub fn snippets_remove(db: Db, id: i64) -> Result<Vec<SnippetView>, String> {
    db.remove_snippet(id).map_err(err)?;
    let list = snippets_list(db)?;
    log::info!("snippets: removed ({} left)", list.len());
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snippets::{Doc, Snippet};

    fn snippet(json: &str) -> Snippet {
        Snippet { id: 7, trigger: "my email signature".to_string(), doc: serde_json::from_str::<Doc>(json).expect("valid doc") }
    }

    #[test]
    fn view_previews_a_formatted_signature_on_one_line() {
        let json = r#"{"type":"doc","content":[
  {"type":"paragraph","content":[{"type":"text","text":"Best, "},{"type":"text","text":"Kevin","marks":[{"type":"bold"}]}]},
  {"type":"bulletList","content":[
    {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"Builder"}]}]},
    {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"Utter","marks":[{"type":"link","attrs":{"href":"https://example.com","target":"_blank"}}]}]}]}]}]}"#;
        let view = snippet_view(snippet(json));
        assert_eq!(view.id, 7);
        assert_eq!(view.trigger, "my email signature");
        assert_eq!(view.preview, "Best, Kevin - Builder - Utter (https://example.com)");
        assert!(view.formatted);
    }

    #[test]
    fn view_cuts_a_long_preview_at_120_characters() {
        let text = "é".repeat(300);
        let json = format!(r#"{{"type":"doc","content":[{{"type":"paragraph","content":[{{"type":"text","text":"{text}"}}]}}]}}"#);
        let view = snippet_view(snippet(&json));
        assert_eq!(view.preview.chars().count(), 120);
        assert!(!view.formatted);
    }
}

// ---- Start with Windows ----

/// Is Utter set to start when the user signs in to Windows? Read from Windows, not a saved copy.
#[tauri::command]
pub fn autostart_get() -> Result<bool, String> {
    crate::autostart::is_on(&crate::autostart::RunKey).map_err(err)
}

/// Dev builds and test copies refuse, so no exe in `target/` or a temp folder starts at sign-in.
#[tauri::command]
pub fn autostart_set(on: bool) -> Result<bool, String> {
    if !crate::autostart::installed() {
        return Err("Start with Windows works only in the installed app, not a dev build or test copy.".into());
    }
    crate::autostart::set(&crate::autostart::RunKey, on).map_err(err)
}

/// Should the page leave a hidden main window hidden? Yes when Windows started Utter at sign-in,
/// or the user has closed the window to the tray: it stays there until opened from the tray.
#[tauri::command]
pub fn stays_in_tray(app: AppHandle) -> bool {
    crate::tray::stays_in_tray(&app)
}

// ---- The one-time "Utter is still running" notice ----

/// The notice's page has its colours and text: show it.
#[tauri::command]
pub fn tray_notice_ready(app: AppHandle) {
    if let Err(e) = crate::tray::show_notice(&app) {
        log::warn!("tray: could not show the notice: {e:#}");
    }
}

/// "Got it".
#[tauri::command]
pub fn tray_notice_close(app: AppHandle) {
    crate::tray::close_notice(&app);
}

// ---- Check for updates (only when the user clicks) ----

/// Asks GitHub for the latest release.
#[tauri::command]
pub async fn update_check() -> Result<crate::updates::UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(|| {
        crate::updates::clean_old_downloads();
        let release = crate::updates::fetch_latest()?;
        let info = crate::updates::info(release.as_ref());
        log::info!("updates: checked ({})", if info.newer { "newer version available" } else { "up to date" });
        Ok::<_, anyhow::Error>(info)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

/// Downloads the installer of `version` (the one the user was offered), checks it, starts it, and
/// quits so it can replace Utter. Asks GitHub again rather than trusting the page, and refuses if
/// the latest release is no longer `version`.
#[tauri::command]
pub async fn update_install(app: AppHandle, version: String) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    if crate::updates::INSTALLING.swap(true, Ordering::SeqCst) {
        return Err("An update is already downloading.".into());
    }
    let result = install_update(&app, version).await;
    if result.is_err() {
        crate::updates::INSTALLING.store(false, Ordering::SeqCst);
    }
    result
}

async fn install_update(app: &AppHandle, version: String) -> Result<(), String> {
    let checked = tauri::async_runtime::spawn_blocking(move || {
        let release = crate::updates::fetch_latest()?.ok_or_else(|| anyhow::anyhow!("no release is published yet"))?;
        anyhow::ensure!(release.version == version, "a newer release came out since you checked; check again");
        anyhow::ensure!(crate::updates::is_newer(&release.version, crate::updates::CURRENT), "Utter is already up to date");
        let installer = release
            .installer
            .ok_or_else(|| anyhow::anyhow!("this release has no single Windows installer; download it from the release page"))?;
        crate::updates::download(&installer)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)?;
    // "/UPDATE": install over this version in place instead of uninstalling it first, which keeps
    // Utter's settings in Windows (like a Task Manager "disabled") as they are. Started before
    // anything is stopped, so if it can't start, Utter carries on as it was.
    checked.launch(&["/S", "/UPDATE", "/R"]).map_err(|e| format!("couldn't start the installer: {e}"))?;
    // The cleanup model's server runs from the install folder; stop it (and one still loading)
    // while the installer waits for Utter to exit (windows/hooks.nsh).
    if let Some(fm) = app.try_state::<Arc<crate::formatting::manager::FormattingManager>>() {
        let fm = fm.inner().clone();
        let _ = tauri::async_runtime::spawn_blocking(move || fm.shutdown_and_wait(std::time::Duration::from_secs(30))).await;
    }
    log::info!("updates: installer started; quitting");
    app.exit(0);
    Ok(())
}

/// Opens a release page of Utter's repository in the default browser.
#[tauri::command]
pub fn update_open_notes(url: String) -> Result<(), String> {
    if !crate::updates::is_release_page(&url) {
        return Err("not a release page".into());
    }
    // Windows' own explorer.exe by full path, never a file of that name next to Utter.
    let windows = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    std::process::Command::new(windows.join("explorer.exe")).arg(&url).spawn().map_err(|e| e.to_string())?;
    Ok(())
}
