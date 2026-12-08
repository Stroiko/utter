//! Tauri commands the UI calls. Errors go back as plain sentences for the UI to show.

use std::sync::Arc;

use tauri::State;

use crate::errors::{AppError, AppErrors};
use crate::store::{DictionaryWord, Store, WordSource};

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
