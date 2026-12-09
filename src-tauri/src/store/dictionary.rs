//! The user's personal dictionary: words the speech model should favour.

use anyhow::bail;
use rusqlite::params;
use serde::Serialize;

use super::Store;

pub const MAX_WORD_LEN: usize = 60;

/// How a word got into the dictionary (shown as a tag in the UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WordSource {
    Manual,
    History,
    Correction,
}

impl WordSource {
    fn as_str(self) -> &'static str {
        match self {
            WordSource::Manual => "manual",
            WordSource::History => "history",
            WordSource::Correction => "correction",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "history" => WordSource::History,
            "correction" => WordSource::Correction,
            _ => WordSource::Manual,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DictionaryWord {
    pub word: String,
    pub source: WordSource,
    /// Unix seconds.
    pub added_at: i64,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Store {
    /// Adds a word, or updates its spelling/source if it exists (case-insensitive).
    pub fn add_word(&self, word: &str, source: WordSource) -> anyhow::Result<()> {
        let word = word.trim();
        if word.is_empty() {
            bail!("word is empty");
        }
        if word.chars().any(char::is_control) {
            bail!("words can't contain tabs, line breaks or other control characters");
        }
        if word.chars().count() > MAX_WORD_LEN {
            bail!("words are limited to {MAX_WORD_LEN} characters");
        }
        self.conn().execute(
            "INSERT INTO dictionary (word_key, word, source, added_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(word_key) DO UPDATE SET word = excluded.word, source = excluded.source",
            params![word.to_lowercase(), word, source.as_str(), now()],
        )?;
        Ok(())
    }

    pub fn remove_word(&self, word: &str) -> anyhow::Result<()> {
        self.conn().execute("DELETE FROM dictionary WHERE word_key = ?1", params![word.trim().to_lowercase()])?;
        Ok(())
    }

    /// How many words are in the dictionary.
    pub fn dictionary_count(&self) -> anyhow::Result<u32> {
        Ok(self.conn().query_row("SELECT COUNT(*) FROM dictionary", [], |r| r.get::<_, i64>(0))? as u32)
    }

    /// All words, newest first.
    pub fn words(&self) -> anyhow::Result<Vec<DictionaryWord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT word, source, added_at FROM dictionary ORDER BY added_at DESC, word")?;
        let rows = stmt.query_map([], |r| {
            Ok(DictionaryWord {
                word: r.get(0)?,
                source: WordSource::parse(&r.get::<_, String>(1)?),
                added_at: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn words(s: &Store) -> Vec<String> {
        s.words().unwrap().into_iter().map(|w| w.word).collect()
    }

    #[test]
    fn add_then_list() {
        let s = Store::open_in_memory().unwrap();
        s.add_word("Medusa", WordSource::Manual).unwrap();
        s.add_word("Tauri", WordSource::Correction).unwrap();
        let all = s.words().unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|w| w.word == "Tauri" && w.source == WordSource::Correction));
    }

    #[test]
    fn add_is_case_insensitive_unique_and_keeps_latest_spelling() {
        let s = Store::open_in_memory().unwrap();
        s.add_word("medusa", WordSource::Manual).unwrap();
        s.add_word("Medusa", WordSource::History).unwrap();
        assert_eq!(words(&s), vec!["Medusa"]);
    }

    #[test]
    fn remove_is_case_insensitive() {
        let s = Store::open_in_memory().unwrap();
        s.add_word("Medusa", WordSource::Manual).unwrap();
        s.remove_word("MEDUSA").unwrap();
        assert!(words(&s).is_empty());
    }

    #[test]
    fn words_are_trimmed() {
        let s = Store::open_in_memory().unwrap();
        s.add_word("  Siobhan \n", WordSource::Manual).unwrap();
        assert_eq!(words(&s), vec!["Siobhan"]);
    }

    #[test]
    fn blank_and_overlong_words_are_rejected() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.add_word("   ", WordSource::Manual).is_err());
        assert!(s.add_word(&"x".repeat(61), WordSource::Manual).is_err());
        assert!(s.add_word(&"x".repeat(60), WordSource::Manual).is_ok());
    }

    #[test]
    fn words_with_control_characters_are_rejected() {
        // A NUL inside a stored word would make every later dictation fail (CString conversion).
        let s = Store::open_in_memory().unwrap();
        assert!(s.add_word("Med\u{0}usa", WordSource::Manual).is_err());
        assert!(s.add_word("Med\tusa", WordSource::Manual).is_err());
        assert!(s.words().unwrap().is_empty());
    }
}
