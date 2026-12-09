//! Local storage: one SQLite file at `%LOCALAPPDATA%\Utter\utter.db`. Nothing leaves the PC.

mod dictionary;
mod history;
mod settings;
mod snippets;

pub use dictionary::{DictionaryWord, WordSource, MAX_WORD_LEN};
pub use history::{HistoryEntry, NewDictation};

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use std::time::Duration;

use anyhow::{bail, Context};
use rusqlite::{Connection, OpenFlags};

const BUSY_TIMEOUT: Duration = Duration::from_secs(3);

/// Schema migrations, applied in order. `PRAGMA user_version` records how many have run.
const MIGRATIONS: &[&str] = &[
    "CREATE TABLE dictionary (
        word_key TEXT PRIMARY KEY,
        word     TEXT NOT NULL,
        source   TEXT NOT NULL,
        added_at INTEGER NOT NULL
    );",
    "CREATE TABLE dictations (
        id          INTEGER PRIMARY KEY,
        created_at  INTEGER NOT NULL,
        text        TEXT    NOT NULL,
        corrected   TEXT,
        app         TEXT,
        audio_ms    INTEGER NOT NULL,
        asr_ms      INTEGER NOT NULL,
        words       INTEGER NOT NULL,
        pasted      INTEGER NOT NULL,
        audio_file  TEXT,
        for_testing INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX dictations_created_at ON dictations(created_at);
    CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    "CREATE TABLE snippets (
        id          INTEGER PRIMARY KEY,
        trigger_key TEXT NOT NULL UNIQUE,
        trigger     TEXT NOT NULL,
        doc         TEXT NOT NULL,
        added_at    INTEGER NOT NULL
    );",
    "ALTER TABLE dictations ADD COLUMN spoken TEXT;",
];

/// Where Utter keeps its database and saved audio: `UTTER_DATA_DIR` if set (e.g. a clean demo
/// profile for filming), else `%LOCALAPPDATA%\Utter`. The model lives elsewhere and is shared.
pub fn data_dir() -> PathBuf {
    data_dir_from(std::env::var_os("UTTER_DATA_DIR"), std::env::var_os("LOCALAPPDATA"))
}

fn data_dir_from(utter_data_dir: Option<OsString>, local_app_data: Option<OsString>) -> PathBuf {
    if let Some(dir) = utter_data_dir.filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    local_app_data.map(PathBuf::from).unwrap_or_else(|| PathBuf::from(".")).join("Utter")
}

/// `<data dir>\utter.db`
pub fn default_db_path() -> PathBuf {
    data_dir().join("utter.db")
}

/// `<data dir>\audio`: saved dictation audio, only when the user turned that on.
pub fn audio_dir() -> PathBuf {
    data_dir().join("audio")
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

    /// Opens an existing database without migrating or writing (for tools like `bench_real` that
    /// run while the app is open).
    pub fn open_read_only(path: &Path) -> anyhow::Result<Self> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("opening {} read-only", path.display()))?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        let version = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
        if version < MIGRATIONS.len() {
            bail!("{} is from an older Utter; open the app once to upgrade it", path.display());
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn init(mut conn: Connection) -> anyhow::Result<Self> {
        conn.busy_timeout(BUSY_TIMEOUT)?;
        // WAL lets a reader (bench_real) overlap the app's writes. In-memory databases ignore it.
        let _: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        let done: usize = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(done) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql).with_context(|| format!("migration {}", i + 1))?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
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
    fn migration_from_v1_keeps_dictionary_words() {
        let dir = std::env::temp_dir().join(format!("utter-test-v1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("utter.db");
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(MIGRATIONS[0]).unwrap();
            c.pragma_update(None, "user_version", 1i64).unwrap();
            c.execute("INSERT INTO dictionary VALUES ('medusa', 'Medusa', 'manual', 1)", []).unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.words().unwrap()[0].word, "Medusa");
        assert!(s.history(None, 10).unwrap().is_empty());
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn migration_from_v2_gains_the_snippets_table() {
        let dir = std::env::temp_dir().join(format!("utter-test-v2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("utter.db");
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(MIGRATIONS[0]).unwrap();
            c.execute_batch(MIGRATIONS[1]).unwrap();
            c.pragma_update(None, "user_version", 2i64).unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert!(s.snippets().unwrap().is_empty());
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn read_only_store_reads_but_cannot_write() {
        let dir = std::env::temp_dir().join(format!("utter-test-ro-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("utter.db");
        Store::open(&path).unwrap().add_word("Medusa", WordSource::Manual).unwrap();
        let ro = Store::open_read_only(&path).unwrap();
        assert_eq!(ro.words().unwrap().len(), 1);
        assert!(ro.add_word("Tauri", WordSource::Manual).is_err());
        drop(ro);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn data_dir_honours_utter_data_dir() {
        let lad = Some(OsString::from(r"C:\Users\x\AppData\Local"));
        assert_eq!(data_dir_from(Some(r"D:\demo-profile".into()), lad.clone()), PathBuf::from(r"D:\demo-profile"));
        assert_eq!(data_dir_from(Some("".into()), lad.clone()), PathBuf::from(r"C:\Users\x\AppData\Local\Utter"));
        assert_eq!(data_dir_from(None, lad), PathBuf::from(r"C:\Users\x\AppData\Local\Utter"));
        assert!(audio_dir().ends_with("audio"));
    }

    #[test]
    fn default_db_path_is_under_localappdata_utter() {
        let p = default_db_path();
        assert!(p.ends_with(std::path::Path::new("Utter").join("utter.db")), "{}", p.display());
    }
}
