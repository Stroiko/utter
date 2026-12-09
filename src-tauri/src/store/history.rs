//! Dictation history: one row per finished dictation. Text stays on this PC.

use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;

use super::Store;
use crate::history::{day_streak, local_day, Stats};
use crate::insights::InsightRow;

/// A finished dictation to record.
pub struct NewDictation<'a> {
    /// Unix seconds.
    pub created_at: i64,
    /// Exactly what was pasted.
    pub text: &'a str,
    /// Foreground process name at key-down, e.g. "slack.exe".
    pub app: Option<&'a str>,
    pub audio_ms: u64,
    pub asr_ms: u64,
    /// False when the text was left on the clipboard.
    pub pasted: bool,
    /// The transcript before snippets expanded, when one fired (then `text` is the pasted result).
    pub spoken: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryEntry {
    pub id: i64,
    /// Unix seconds.
    pub created_at: i64,
    pub text: String,
    /// The user's fixed version, if they edited it.
    pub corrected: Option<String>,
    pub app: Option<String>,
    pub audio_ms: u64,
    pub asr_ms: u64,
    pub words: u32,
    pub pasted: bool,
    pub has_audio: bool,
    pub for_testing: bool,
    /// True when a snippet fired: `text` is the expansion and the row can't be edited.
    pub snippet: bool,
}

const COLUMNS: &str = "id, created_at, text, corrected, app, audio_ms, asr_ms, words, pasted, audio_file IS NOT NULL, for_testing, spoken IS NOT NULL";

fn entry(r: &Row) -> rusqlite::Result<HistoryEntry> {
    Ok(HistoryEntry {
        id: r.get(0)?,
        created_at: r.get(1)?,
        text: r.get(2)?,
        corrected: r.get(3)?,
        app: r.get(4)?,
        audio_ms: r.get::<_, i64>(5)? as u64,
        asr_ms: r.get::<_, i64>(6)? as u64,
        words: r.get::<_, i64>(7)? as u32,
        pasted: r.get(8)?,
        has_audio: r.get(9)?,
        for_testing: r.get(10)?,
        snippet: r.get(11)?,
    })
}

/// `LIKE` pattern matching `term` literally (`\` escapes `%`, `_` and itself).
fn like_pattern(term: &str) -> String {
    let mut p = String::from("%");
    for c in term.chars() {
        if matches!(c, '%' | '_' | '\\') {
            p.push('\\');
        }
        p.push(c);
    }
    p.push('%');
    p
}

impl Store {
    pub fn add_dictation(&self, d: &NewDictation) -> anyhow::Result<i64> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO dictations (created_at, text, app, audio_ms, asr_ms, words, pasted, spoken) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![d.created_at, d.text, d.app, d.audio_ms as i64, d.asr_ms as i64, d.spoken.unwrap_or(d.text).split_whitespace().count() as i64, d.pasted, d.spoken],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Newest first. `search` matches the original or corrected text, case-insensitively (ASCII).
    pub fn history(&self, search: Option<&str>, limit: u32) -> anyhow::Result<Vec<HistoryEntry>> {
        let conn = self.conn();
        let search = search.map(str::trim).filter(|s| !s.is_empty());
        let rows = match search {
            Some(term) => {
                let mut stmt = conn.prepare(&format!(
                    "SELECT {COLUMNS} FROM dictations
                     WHERE text LIKE ?1 ESCAPE '\\' OR corrected LIKE ?1 ESCAPE '\\'
                     ORDER BY created_at DESC, id DESC LIMIT ?2"
                ))?;
                let rows = stmt.query_map(params![like_pattern(term), limit], entry)?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            None => {
                let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM dictations ORDER BY created_at DESC, id DESC LIMIT ?1"))?;
                let rows = stmt.query_map(params![limit], entry)?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
        };
        Ok(rows)
    }

    pub fn dictation(&self, id: i64) -> anyhow::Result<Option<HistoryEntry>> {
        Ok(self.conn().query_row(&format!("SELECT {COLUMNS} FROM dictations WHERE id = ?1"), params![id], entry).optional()?)
    }

    /// What was said for a dictation where a snippet fired (`None` for any other dictation).
    pub fn spoken(&self, id: i64) -> anyhow::Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT spoken FROM dictations WHERE id = ?1", params![id], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten())
    }

    /// Removes the row. Returns its audio file name (if any) so the caller can delete the file.
    pub fn delete_dictation(&self, id: i64) -> anyhow::Result<Option<String>> {
        let file = self.audio_file(id)?;
        self.conn().execute("DELETE FROM dictations WHERE id = ?1", params![id])?;
        Ok(file)
    }

    pub fn set_corrected(&self, id: i64, text: &str) -> anyhow::Result<()> {
        self.conn().execute("UPDATE dictations SET corrected = ?2 WHERE id = ?1", params![id, text])?;
        Ok(())
    }

    pub fn set_for_testing(&self, id: i64, on: bool) -> anyhow::Result<()> {
        self.conn().execute("UPDATE dictations SET for_testing = ?2 WHERE id = ?1", params![id, on])?;
        Ok(())
    }

    pub fn set_audio_file(&self, id: i64, file: Option<&str>) -> anyhow::Result<()> {
        self.conn().execute("UPDATE dictations SET audio_file = ?2 WHERE id = ?1", params![id, file])?;
        Ok(())
    }

    pub fn audio_file(&self, id: i64) -> anyhow::Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT audio_file FROM dictations WHERE id = ?1", params![id], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten())
    }

    /// Every row with saved audio: (id, file name, created_at, for_testing).
    pub fn audio_files(&self) -> anyhow::Result<Vec<(i64, String, i64, bool)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, audio_file, created_at, for_testing FROM dictations WHERE audio_file IS NOT NULL ORDER BY id")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Home page stats as of `now` (unix seconds), with days counted in the user's time zone.
    pub fn stats(&self, now: i64, tz_offset_min: i32) -> anyhow::Result<Stats> {
        let conn = self.conn();
        let (total_words, audio_ms): (i64, i64) =
            conn.query_row("SELECT COALESCE(SUM(words), 0), COALESCE(SUM(audio_ms), 0) FROM dictations", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut stmt = conn.prepare("SELECT created_at FROM dictations ORDER BY created_at DESC")?;
        let mut days: Vec<i64> = stmt.query_map([], |r| r.get::<_, i64>(0))?.map(|t| t.map(|t| local_day(t, tz_offset_min))).collect::<Result<_, _>>()?;
        days.dedup();
        let wpm = (audio_ms >= 60_000).then(|| ((total_words as f64) / (audio_ms as f64 / 60_000.0)).round() as u32);
        Ok(Stats { total_words: total_words as u64, wpm, streak_days: day_streak(&days, local_day(now, tz_offset_min)) })
    }

    /// Every dictation as the Insights page needs it, oldest first.
    pub fn insight_rows(&self) -> anyhow::Result<Vec<InsightRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT created_at, COALESCE(spoken, text), CASE WHEN spoken IS NULL THEN corrected END, app, audio_ms, words FROM dictations ORDER BY created_at, id")?;
        let rows = stmt.query_map([], |r| {
            Ok(InsightRow {
                created_at: r.get(0)?,
                text: r.get(1)?,
                corrected: r.get(2)?,
                app: r.get(3)?,
                audio_ms: r.get::<_, i64>(4)? as u64,
                words: r.get::<_, i64>(5)? as u32,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Clips marked "Use for testing" that still have audio: (id, file name, reference text).
    /// The reference is the corrected text when there is one.
    pub fn testing_clips(&self) -> anyhow::Result<Vec<(i64, String, String)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, audio_file, COALESCE(corrected, text) FROM dictations
             WHERE for_testing = 1 AND audio_file IS NOT NULL ORDER BY id",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn add(s: &Store, at: i64, text: &str) -> i64 {
        s.add_dictation(&NewDictation { created_at: at, text, app: Some("notepad.exe"), audio_ms: 1000, asr_ms: 50, pasted: true, spoken: None }).unwrap()
    }

    fn texts(v: &[HistoryEntry]) -> Vec<&str> {
        v.iter().map(|e| e.text.as_str()).collect()
    }

    #[test]
    fn add_then_history_newest_first() {
        let s = Store::open_in_memory().unwrap();
        add(&s, 100, "First one.");
        add(&s, 200, "One two three.");
        let h = s.history(None, 10).unwrap();
        assert_eq!(texts(&h), vec!["One two three.", "First one."]);
        assert_eq!(h[0].words, 3);
        assert_eq!(h[0].app.as_deref(), Some("notepad.exe"));
        assert!(h[0].pasted && !h[0].has_audio && !h[0].for_testing && h[0].corrected.is_none());
    }

    #[test]
    fn history_search_matches_text_and_corrected_and_escapes_wildcards() {
        let s = Store::open_in_memory().unwrap();
        let a = add(&s, 100, "Ship the build");
        add(&s, 200, "100% done");
        s.set_corrected(a, "Ship the Medusa build").unwrap();
        assert_eq!(texts(&s.history(Some("medusa"), 10).unwrap()), vec!["Ship the build"]);
        assert_eq!(texts(&s.history(Some("%"), 10).unwrap()), vec!["100% done"]);
        assert!(s.history(Some("_"), 10).unwrap().is_empty());
        assert_eq!(s.history(Some("  "), 10).unwrap().len(), 2, "blank search lists everything");
    }

    #[test]
    fn insight_rows_returns_all_rows_oldest_first() {
        let s = Store::open_in_memory().unwrap();
        let a = add(&s, 200, "Second one here.");
        add(&s, 100, "First.");
        s.set_corrected(a, "Second one, fixed.").unwrap();
        let rows = s.insight_rows().unwrap();
        assert_eq!(rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), vec!["First.", "Second one here."]);
        assert_eq!(rows[1].corrected.as_deref(), Some("Second one, fixed."));
        assert_eq!((rows[1].words, rows[1].audio_ms, rows[1].app.as_deref()), (3, 1000, Some("notepad.exe")));
        s.add_word("Medusa", crate::store::WordSource::Manual).unwrap();
        assert_eq!(s.dictionary_count().unwrap(), 1);
    }

    #[test]
    fn history_limit_is_respected() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..5 {
            add(&s, i, "x");
        }
        assert_eq!(s.history(None, 3).unwrap().len(), 3);
    }

    #[test]
    fn delete_returns_audio_file_and_removes_row() {
        let s = Store::open_in_memory().unwrap();
        let id = add(&s, 100, "x");
        s.set_audio_file(id, Some("1.wav")).unwrap();
        assert_eq!(s.delete_dictation(id).unwrap().as_deref(), Some("1.wav"));
        assert!(s.dictation(id).unwrap().is_none());
        assert_eq!(s.delete_dictation(id).unwrap(), None);
    }

    #[test]
    fn set_for_testing_and_corrected_roundtrip() {
        let s = Store::open_in_memory().unwrap();
        let id = add(&s, 100, "x");
        s.set_for_testing(id, true).unwrap();
        s.set_corrected(id, "y").unwrap();
        let e = s.dictation(id).unwrap().unwrap();
        assert!(e.for_testing);
        assert_eq!(e.corrected.as_deref(), Some("y"));
        s.set_for_testing(id, false).unwrap();
        assert!(!s.dictation(id).unwrap().unwrap().for_testing);
    }

    #[test]
    fn testing_clips_only_marked_with_audio_and_reference_prefers_corrected() {
        let s = Store::open_in_memory().unwrap();
        let marked_audio = add(&s, 1, "raw a");
        let marked_no_audio = add(&s, 2, "raw b");
        let unmarked_audio = add(&s, 3, "raw c");
        let marked_corrected = add(&s, 4, "raw d");
        for id in [marked_audio, unmarked_audio, marked_corrected] {
            s.set_audio_file(id, Some(&format!("{id}.wav"))).unwrap();
        }
        for id in [marked_audio, marked_no_audio, marked_corrected] {
            s.set_for_testing(id, true).unwrap();
        }
        s.set_corrected(marked_corrected, "fixed d").unwrap();
        let clips = s.testing_clips().unwrap();
        assert_eq!(
            clips,
            vec![
                (marked_audio, format!("{marked_audio}.wav"), "raw a".to_string()),
                (marked_corrected, format!("{marked_corrected}.wav"), "fixed d".to_string()),
            ]
        );
    }

    #[test]
    fn audio_files_lists_rows_with_audio() {
        let s = Store::open_in_memory().unwrap();
        let a = add(&s, 10, "a");
        add(&s, 20, "b");
        s.set_audio_file(a, Some("a.wav")).unwrap();
        s.set_for_testing(a, true).unwrap();
        assert_eq!(s.audio_files().unwrap(), vec![(a, "a.wav".to_string(), 10, true)]);
        assert_eq!(s.audio_file(a).unwrap().as_deref(), Some("a.wav"));
        s.set_audio_file(a, None).unwrap();
        assert!(s.audio_files().unwrap().is_empty());
    }

    fn add_snippet(s: &Store, at: i64, text: &str, spoken: &str) -> i64 {
        s.add_dictation(&NewDictation { created_at: at, text, app: None, audio_ms: 1000, asr_ms: 50, pasted: true, spoken: Some(spoken) }).unwrap()
    }

    #[test]
    fn spoken_is_kept_only_for_snippet_dictations() {
        let s = Store::open_in_memory().unwrap();
        let snippet = add_snippet(&s, 1, "me@example.com", "My email.");
        let plain = add(&s, 2, "Hello there.");
        assert_eq!(s.spoken(snippet).unwrap(), Some("My email.".to_string()));
        assert_eq!(s.spoken(plain).unwrap(), None);
        assert_eq!(s.spoken(999).unwrap(), None);
    }

    #[test]
    fn snippet_dictation_counts_spoken_words() {
        let s = Store::open_in_memory().unwrap();
        let long = vec!["word"; 40].join(" ");
        let id = add_snippet(&s, 100, &long, "My email.");
        let e = s.dictation(id).unwrap().unwrap();
        assert_eq!(e.words, 2);
        assert!(e.snippet);
        assert_eq!(e.text, long, "the pasted text is kept");
        assert_eq!(s.stats(100, 0).unwrap().total_words, 2);
    }

    #[test]
    fn insight_rows_use_spoken_text() {
        let s = Store::open_in_memory().unwrap();
        let id = add_snippet(&s, 100, "me@example.com is my address, write any time.", "My email.");
        s.set_corrected(id, "stale fix").unwrap();
        let rows = s.insight_rows().unwrap();
        assert_eq!(rows[0].text, "My email.");
        assert_eq!(rows[0].corrected, None);
        assert_eq!(rows[0].words, 2);
    }

    #[test]
    fn ordinary_dictation_is_not_a_snippet_row() {
        let s = Store::open_in_memory().unwrap();
        let id = add(&s, 100, "Just words.");
        s.set_corrected(id, "Just fixed words.").unwrap();
        assert!(!s.dictation(id).unwrap().unwrap().snippet);
        let rows = s.insight_rows().unwrap();
        assert_eq!(rows[0].text, "Just words.");
        assert_eq!(rows[0].corrected.as_deref(), Some("Just fixed words."));
    }
}
