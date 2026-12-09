//! The Insights page: usage numbers and "your voice" cards, worked out from local history.
//! Pure: rows in, one serialisable bundle out. Nothing leaves the PC.

mod usage;
mod voice;

use serde::Serialize;

pub use usage::{AppShare, Usage};
pub use voice::{Peak, Profile, Voice};

/// One dictation as Insights needs it.
#[derive(Debug, Clone)]
pub struct InsightRow {
    /// Unix seconds.
    pub created_at: i64,
    pub text: String,
    /// The user's fixed version, if they edited it.
    pub corrected: Option<String>,
    /// Foreground process name, e.g. "slack.exe".
    pub app: Option<String>,
    pub audio_ms: u64,
    pub words: u32,
}

impl InsightRow {
    /// What the user ended up with: the fixed version when there is one.
    pub fn final_text(&self) -> &str {
        self.corrected.as_deref().unwrap_or(&self.text)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Insights {
    pub usage: Usage,
    pub voice: Voice,
}

/// `rows` in any order. `dictionary_words`: words in the user's dictionary.
pub fn compute(rows: &[InsightRow], dictionary_words: u32, now: i64, tz_offset_min: i32) -> Insights {
    Insights { usage: usage::compute(rows, dictionary_words, now, tz_offset_min), voice: voice::compute(rows, tz_offset_min) }
}

const APP_NAMES: &[(&str, &str)] = &[
    ("code.exe", "VS Code"),
    ("cursor.exe", "Cursor"),
    ("windowsterminal.exe", "Terminal"),
    ("msedge.exe", "Edge"),
    ("chrome.exe", "Chrome"),
    ("firefox.exe", "Firefox"),
    ("winword.exe", "Word"),
    ("outlook.exe", "Outlook"),
    ("olk.exe", "Outlook"),
    ("slack.exe", "Slack"),
    ("ms-teams.exe", "Teams"),
    ("discord.exe", "Discord"),
    ("claude.exe", "Claude"),
    ("t3 code.exe", "T3 Code"),
    ("t3code.exe", "T3 Code"),
    ("notepad.exe", "Notepad"),
];

/// A readable name for a process, e.g. "slack.exe" → "Slack". `None` → "Unknown app".
pub fn app_label(exe: Option<&str>) -> String {
    let Some(exe) = exe.map(str::trim).filter(|e| !e.is_empty()) else {
        return "Unknown app".into();
    };
    let key = exe.to_lowercase();
    if let Some((_, name)) = APP_NAMES.iter().find(|(k, _)| *k == key) {
        return (*name).into();
    }
    let base = exe.strip_suffix(".exe").or_else(|| exe.strip_suffix(".EXE")).unwrap_or(exe);
    let mut chars = base.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => "Unknown app".into(),
    }
}

/// The weekday of a local day number, 0 = Sunday (day 0, 1970-01-01, was a Thursday).
pub(crate) fn weekday(day: i64) -> u8 {
    (day + 4).rem_euclid(7) as u8
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn row(at: i64, text: &str, app: Option<&str>) -> InsightRow {
        InsightRow {
            created_at: at,
            text: text.into(),
            corrected: None,
            app: app.map(Into::into),
            audio_ms: 1_000,
            words: text.split_whitespace().count() as u32,
        }
    }

    #[test]
    fn app_label_maps_known_and_capitalises_others() {
        assert_eq!(app_label(Some("slack.exe")), "Slack");
        assert_eq!(app_label(Some("Code.exe")), "VS Code");
        assert_eq!(app_label(Some("obsidian.exe")), "Obsidian");
        assert_eq!(app_label(None), "Unknown app");
        assert_eq!(app_label(Some("  ")), "Unknown app");
    }

    #[test]
    fn weekday_of_epoch_is_thursday() {
        assert_eq!(weekday(0), 4);
        assert_eq!(weekday(3), 0, "1970-01-04 was a Sunday");
        assert_eq!(weekday(-1), 3);
    }

    #[test]
    fn insights_on_empty_history() {
        let i = compute(&[], 0, 1_796_688_000, 0);
        assert_eq!(i.usage.total_words, 0);
        assert_eq!(i.usage.wpm, None);
        assert_eq!(i.usage.change_pct, None);
        assert!(i.usage.apps.is_empty());
        assert!(i.usage.calendar.iter().all(|&w| w == 0));
        assert!((147..=154).contains(&i.usage.calendar.len()));
        assert_eq!(i.voice, Voice { profile: None, catchphrase: None, top_word: None, top_corrected: None, peak: None });
    }
}
