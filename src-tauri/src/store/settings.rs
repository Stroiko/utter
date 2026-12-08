//! App settings as key/value rows.

use rusqlite::{params, OptionalExtension};

use super::Store;

const SAVE_AUDIO: &str = "save_audio";
const LEARN_CORRECTIONS: &str = "learn_corrections";

impl Store {
    fn setting(&self, key: &str) -> anyhow::Result<Option<String>> {
        Ok(self.conn().query_row("SELECT value FROM settings WHERE key = ?1", params![key], |r| r.get(0)).optional()?)
    }

    fn set_setting(&self, key: &str, value: &str) -> anyhow::Result<()> {
        self.conn().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Save each dictation's audio? Off unless the user turned it on.
    pub fn save_audio(&self) -> anyhow::Result<bool> {
        Ok(self.setting(SAVE_AUDIO)?.as_deref() == Some("1"))
    }

    pub fn set_save_audio(&self, on: bool) -> anyhow::Result<()> {
        self.set_setting(SAVE_AUDIO, if on { "1" } else { "0" })
    }

    /// Watch pasted text for corrections? On unless the user turned it off.
    pub fn learn_corrections(&self) -> anyhow::Result<bool> {
        Ok(self.setting(LEARN_CORRECTIONS)?.as_deref() != Some("0"))
    }

    pub fn set_learn_corrections(&self, on: bool) -> anyhow::Result<()> {
        self.set_setting(LEARN_CORRECTIONS, if on { "1" } else { "0" })
    }
}

#[cfg(test)]
mod tests {
    use crate::store::Store;

    #[test]
    fn learn_corrections_defaults_on_and_roundtrips() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.learn_corrections().unwrap());
        s.set_learn_corrections(false).unwrap();
        assert!(!s.learn_corrections().unwrap());
        s.set_learn_corrections(true).unwrap();
        assert!(s.learn_corrections().unwrap());
    }

    #[test]
    fn save_audio_defaults_off_and_roundtrips() {
        let s = Store::open_in_memory().unwrap();
        assert!(!s.save_audio().unwrap());
        s.set_save_audio(true).unwrap();
        assert!(s.save_audio().unwrap());
        s.set_save_audio(false).unwrap();
        assert!(!s.save_audio().unwrap());
    }
}
