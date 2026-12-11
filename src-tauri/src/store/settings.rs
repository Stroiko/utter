//! App settings as key/value rows.

use rusqlite::{params, OptionalExtension};

use super::Store;

const SAVE_AUDIO: &str = "save_audio";
const LEARN_CORRECTIONS: &str = "learn_corrections";
const MIC_DEVICE: &str = "mic_device";
const MIC_DEVICE_NAME: &str = "mic_device_name";
const SHOW_INDICATOR: &str = "show_indicator";
const REMOVE_FILLERS: &str = "remove_fillers";
const THEME: &str = "theme";
const SHORTCUTS: &str = "shortcuts";
const SMART_FORMATTING: &str = "smart_formatting";
const STYLES: &str = "styles";
const CLOSE_TO_TRAY: &str = "close_to_tray";
const TRAY_NOTICE_SEEN: &str = "tray_notice_seen";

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

    /// The microphone the user picked (its Windows endpoint ID), or `None` for the Windows default.
    pub fn mic_device(&self) -> anyhow::Result<Option<String>> {
        Ok(self.setting(MIC_DEVICE)?.filter(|s| !s.is_empty()))
    }

    /// The picked microphone's name when it was chosen, to show while it's unplugged.
    pub fn mic_device_name(&self) -> anyhow::Result<Option<String>> {
        Ok(self.setting(MIC_DEVICE_NAME)?.filter(|s| !s.is_empty()))
    }

    /// `Some((id, name))` picks a mic; `None` goes back to the Windows default.
    pub fn set_mic_device(&self, mic: Option<(&str, &str)>) -> anyhow::Result<()> {
        match mic.filter(|(id, _)| !id.is_empty()) {
            Some((id, name)) => {
                self.set_setting(MIC_DEVICE, id)?;
                self.set_setting(MIC_DEVICE_NAME, name)
            }
            None => {
                self.conn().execute("DELETE FROM settings WHERE key IN (?1, ?2)", params![MIC_DEVICE, MIC_DEVICE_NAME])?;
                Ok(())
            }
        }
    }

    /// Remove filler sounds ("um", "uh") from dictations? On unless the user turned it off.
    pub fn remove_fillers(&self) -> anyhow::Result<bool> {
        Ok(self.setting(REMOVE_FILLERS)?.as_deref() != Some("0"))
    }

    pub fn set_remove_fillers(&self, on: bool) -> anyhow::Result<()> {
        self.set_setting(REMOVE_FILLERS, if on { "1" } else { "0" })
    }

    /// Show the small "listening" pill while dictating? On unless the user turned it off.
    pub fn show_indicator(&self) -> anyhow::Result<bool> {
        Ok(self.setting(SHOW_INDICATOR)?.as_deref() != Some("0"))
    }

    pub fn set_show_indicator(&self, on: bool) -> anyhow::Result<()> {
        self.set_setting(SHOW_INDICATOR, if on { "1" } else { "0" })
    }

    /// Does closing the window keep Utter running in the tray (rather than quit)? On unless the
    /// user turned it off.
    pub fn close_to_tray(&self) -> anyhow::Result<bool> {
        Ok(self.setting(CLOSE_TO_TRAY)?.as_deref() != Some("0"))
    }

    pub fn set_close_to_tray(&self, on: bool) -> anyhow::Result<()> {
        self.set_setting(CLOSE_TO_TRAY, if on { "1" } else { "0" })
    }

    /// Has the one-time "Utter is still running" notice been shown?
    pub fn tray_notice_seen(&self) -> anyhow::Result<bool> {
        Ok(self.setting(TRAY_NOTICE_SEEN)?.as_deref() == Some("1"))
    }

    pub fn set_tray_notice_seen(&self) -> anyhow::Result<()> {
        self.set_setting(TRAY_NOTICE_SEEN, "1")
    }

    /// Run dictations through the cleanup model? Off unless the user turned it on.
    pub fn smart_formatting(&self) -> anyhow::Result<bool> {
        Ok(self.setting(SMART_FORMATTING)?.as_deref() == Some("1"))
    }

    pub fn set_smart_formatting(&self, on: bool) -> anyhow::Result<()> {
        self.set_setting(SMART_FORMATTING, if on { "1" } else { "0" })
    }

    /// The chosen theme. Cream if none was chosen or what's stored can't be read.
    pub fn theme(&self) -> crate::theme::Theme {
        self.setting(THEME)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .filter(crate::theme::is_valid)
            .unwrap_or_default()
    }

    pub fn set_theme(&self, theme: &crate::theme::Theme) -> anyhow::Result<()> {
        self.set_setting(THEME, &serde_json::to_string(theme)?)
    }

    /// The user's shortcuts. The defaults if none were changed or what's stored can't be read.
    pub fn shortcuts(&self) -> crate::hotkey::Shortcuts {
        self.setting(SHORTCUTS)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<crate::hotkey::Shortcuts>(&json).ok())
            .map(crate::hotkey::Shortcuts::sanitized)
            .unwrap_or_default()
    }

    pub fn set_shortcuts(&self, shortcuts: &crate::hotkey::Shortcuts) -> anyhow::Result<()> {
        self.set_setting(SHORTCUTS, &serde_json::to_string(shortcuts)?)
    }

    /// The tone for each kind of app. Formal everywhere if none was chosen or what's stored can't be read.
    pub fn styles(&self) -> crate::style::Styles {
        self.setting(STYLES)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<crate::style::Styles>(&json).ok())
            .map(crate::style::Styles::sanitized)
            .unwrap_or_default()
    }

    pub fn set_styles(&self, styles: &crate::style::Styles) -> anyhow::Result<()> {
        self.set_setting(STYLES, &serde_json::to_string(styles)?)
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
        s.set_mic_device(Some(("wasapi:{shure}", "Microphone (Shure MV7+)"))).unwrap();
        assert_eq!(s.mic_device().unwrap().as_deref(), Some("wasapi:{shure}"));
        assert_eq!(s.mic_device_name().unwrap().as_deref(), Some("Microphone (Shure MV7+)"));
        s.set_mic_device(Some(("", "x"))).unwrap();
        assert_eq!(s.mic_device().unwrap(), None, "blank means the Windows default");
        s.set_mic_device(Some(("wasapi:{x}", "X"))).unwrap();
        s.set_mic_device(None).unwrap();
        assert_eq!(s.mic_device().unwrap(), None);
        assert_eq!(s.mic_device_name().unwrap(), None);
    }

    #[test]
    fn smart_formatting_defaults_off_and_roundtrips() {
        let s = Store::open_in_memory().unwrap();
        assert!(!s.smart_formatting().unwrap());
        s.set_smart_formatting(true).unwrap();
        assert!(s.smart_formatting().unwrap());
        s.set_smart_formatting(false).unwrap();
        assert!(!s.smart_formatting().unwrap());
    }

    #[test]
    fn remove_fillers_defaults_on_and_roundtrips() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.remove_fillers().unwrap());
        s.set_remove_fillers(false).unwrap();
        assert!(!s.remove_fillers().unwrap());
        s.set_remove_fillers(true).unwrap();
        assert!(s.remove_fillers().unwrap());
    }

    #[test]
    fn close_to_tray_defaults_on_and_roundtrips() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.close_to_tray().unwrap());
        s.set_close_to_tray(false).unwrap();
        assert!(!s.close_to_tray().unwrap());
        s.set_close_to_tray(true).unwrap();
        assert!(s.close_to_tray().unwrap());
    }

    #[test]
    fn the_tray_notice_is_unseen_until_marked() {
        let s = Store::open_in_memory().unwrap();
        assert!(!s.tray_notice_seen().unwrap());
        s.set_tray_notice_seen().unwrap();
        assert!(s.tray_notice_seen().unwrap());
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
    fn theme_defaults_to_cream_and_roundtrips() {
        use crate::theme::Theme;
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.theme(), Theme::default());
        let custom = Theme::Custom { primary: "#ff0000".into(), secondary: "#101010".into(), tertiary: None };
        s.set_theme(&custom).unwrap();
        assert_eq!(s.theme(), custom);
        s.set_theme(&Theme::Preset { id: "dark".into() }).unwrap();
        assert_eq!(s.theme(), Theme::Preset { id: "dark".into() });
    }

    #[test]
    fn garbled_stored_theme_falls_back_to_cream() {
        let s = Store::open_in_memory().unwrap();
        s.set_setting("theme", "{not json").unwrap();
        assert_eq!(s.theme(), crate::theme::Theme::default());
        s.set_setting("theme", r##"{"kind":"custom","primary":"#fff","secondary":"#000000","tertiary":null}"##).unwrap();
        assert_eq!(s.theme(), crate::theme::Theme::default(), "valid JSON, bad colour");
    }

    #[test]
    fn styles_default_to_formal_and_roundtrip() {
        use crate::style::{Styles, Tone};
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.styles(), Styles::default());
        let chosen = Styles { personal: Tone::VeryCasual, work: Tone::Casual, email: Tone::Formal, other: Tone::Excited };
        s.set_styles(&chosen).unwrap();
        assert_eq!(s.styles(), chosen);
    }

    #[test]
    fn garbled_stored_styles_fall_back_to_formal() {
        use crate::style::{Styles, Tone};
        let s = Store::open_in_memory().unwrap();
        s.set_setting("styles", "{not json").unwrap();
        assert_eq!(s.styles(), Styles::default());
        s.set_setting("styles", r#"{"personal":"casual","work":"very_casual","email":"formal","other":"formal"}"#).unwrap();
        assert_eq!(s.styles().work, Tone::Formal, "very casual is personal-only");
        assert_eq!(s.styles().personal, Tone::Casual);
    }

    #[test]
    fn shortcuts_default_and_roundtrip_and_bad_values_reset() {
        use crate::hotkey::{Combo, ShortcutId, Shortcuts};
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.shortcuts(), Shortcuts::default());
        let mut changed = Shortcuts::default();
        changed.set(ShortcutId::PushToTalk, Combo { key: Some(0x77), ..Default::default() }).unwrap();
        s.set_shortcuts(&changed).unwrap();
        assert_eq!(s.shortcuts(), changed);
        s.set_setting("shortcuts", "{not json").unwrap();
        assert_eq!(s.shortcuts(), Shortcuts::default());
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
