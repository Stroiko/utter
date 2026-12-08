//! App settings as key/value rows.

use rusqlite::{params, OptionalExtension};

use super::Store;

const SAVE_AUDIO: &str = "save_audio";
const LEARN_CORRECTIONS: &str = "learn_corrections";
const MIC_DEVICE: &str = "mic_device";
const SHOW_INDICATOR: &str = "show_indicator";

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

    /// The microphone the user picked (its Windows name), or `None` for the Windows default.
    pub fn mic_device(&self) -> anyhow::Result<Option<String>> {
        Ok(self.setting(MIC_DEVICE)?.filter(|s| !s.is_empty()))
    }

    pub fn set_mic_device(&self, name: Option<&str>) -> anyhow::Result<()> {
        match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => self.set_setting(MIC_DEVICE, n),
            None => {
                self.conn().execute("DELETE FROM settings WHERE key = ?1", params![MIC_DEVICE])?;
                Ok(())
            }
        }
    }

    /// Show the small "listening" pill while dictating? On unless the user turned it off.
    pub fn show_indicator(&self) -> anyhow::Result<bool> {
        Ok(self.setting(SHOW_INDICATOR)?.as_deref() != Some("0"))
    }

    pub fn set_show_indicator(&self, on: bool) -> anyhow::Result<()> {
        self.set_setting(SHOW_INDICATOR, if on { "1" } else { "0" })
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
    fn mic_device_defaults_to_windows_default_and_roundtrips() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.mic_device().unwrap(), None);
        s.set_mic_device(Some("Microphone (Shure MV7+)")).unwrap();
        assert_eq!(s.mic_device().unwrap().as_deref(), Some("Microphone (Shure MV7+)"));
        s.set_mic_device(Some("  ")).unwrap();
        assert_eq!(s.mic_device().unwrap(), None, "blank means the Windows default");
        s.set_mic_device(Some("X")).unwrap();
        s.set_mic_device(None).unwrap();
        assert_eq!(s.mic_device().unwrap(), None);
    }

    #[test]
    fn show_indicator_defaults_on_and_roundtrips() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.show_indicator().unwrap());
        s.set_show_indicator(false).unwrap();
        assert!(!s.show_indicator().unwrap());
        s.set_show_indicator(true).unwrap();
        assert!(s.show_indicator().unwrap());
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
