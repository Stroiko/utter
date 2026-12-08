//! Tauri commands the UI calls. Errors go back as plain sentences for the UI to show.

use std::sync::Arc;

use tauri::State;

use crate::store::{DictionaryWord, Store, WordSource};

type Db<'a> = State<'a, Arc<Store>>;

#[tauri::command]
pub fn dictionary_list(db: Db) -> Result<Vec<DictionaryWord>, String> {
    db.words().map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn dictionary_add(db: Db, word: String) -> Result<Vec<DictionaryWord>, String> {
    db.add_word(&word, WordSource::Manual).map_err(|e| format!("{e:#}"))?;
    log::info!("dictionary: word added ({} total)", db.words().map(|w| w.len()).unwrap_or(0));
    dictionary_list(db)
}

#[tauri::command]
pub fn dictionary_remove(db: Db, word: String) -> Result<Vec<DictionaryWord>, String> {
    db.remove_word(&word).map_err(|e| format!("{e:#}"))?;
    dictionary_list(db)
}
