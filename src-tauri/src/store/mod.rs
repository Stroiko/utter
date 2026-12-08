//! Local storage: one SQLite file at `%LOCALAPPDATA%\Utter\utter.db`. Nothing leaves the PC.

mod dictionary;

pub use dictionary::{DictionaryWord, WordSource};

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context;
use rusqlite::Connection;

/// Schema migrations, applied in order. `PRAGMA user_version` records how many have run.
const MIGRATIONS: &[&str] = &["CREATE TABLE dictionary (
        word_key TEXT PRIMARY KEY,
        word     TEXT NOT NULL,
        source   TEXT NOT NULL,
        added_at INTEGER NOT NULL
    );"];

/// `%LOCALAPPDATA%\Utter\utter.db`
pub fn default_db_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Utter").join("utter.db")
}

/// Thread-safe handle to the local database. Cheap to share via `Arc`.
pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        Self::init(Connection::open(path).with_context(|| format!("opening {}", path.display()))?)
    }

    pub fn open_in_memory() -> anyhow::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> anyhow::Result<Self> {
        let done: usize = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(done) {
            conn.execute_batch(sql).with_context(|| format!("migration {}", i + 1))?;
            conn.pragma_update(None, "user_version", (i + 1) as i64)?;
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_idempotent() {
        let dir = std::env::temp_dir().join(format!("utter-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("utter.db");
        {
            let s = Store::open(&path).unwrap();
            s.add_word("Medusa", WordSource::Manual).unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.words().unwrap().len(), 1);
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn default_db_path_is_under_localappdata_utter() {
        let p = default_db_path();
        assert!(p.ends_with(std::path::Path::new("Utter").join("utter.db")), "{}", p.display());
    }
}
