//! Saved snippets: a short trigger that expands into stored, optionally formatted text.

use anyhow::bail;
use rusqlite::{params, ErrorCode};

use super::Store;
use crate::snippets::{Doc, NewSnippet, Snippet};

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Turns a unique-key violation into the message the user sees; other errors pass through.
fn map_write_error(e: rusqlite::Error, trigger: &str) -> anyhow::Error {
    match &e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == ErrorCode::ConstraintViolation => {
            anyhow::anyhow!("\"{trigger}\" already exists in your snippets.")
        }
        _ => e.into(),
    }
}

impl Store {
    /// All snippets, ordered by trigger key. Rows whose document no longer parses are skipped.
    pub fn snippets(&self) -> anyhow::Result<Vec<Snippet>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, trigger, doc FROM snippets ORDER BY trigger_key")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (id, trigger, doc) = row?;
            match serde_json::from_str::<Doc>(&doc) {
                Ok(doc) => out.push(Snippet { id, trigger, doc }),
                Err(e) => log::warn!("snippets: skipping #{id}, its saved text is unreadable: {e}"),
            }
        }
        Ok(out)
    }

    /// Saves a new snippet and returns its id. Refuses a trigger that matches an existing one.
    pub fn add_snippet(&self, s: &NewSnippet) -> anyhow::Result<i64> {
        let doc = serde_json::to_string(&s.doc)?;
        let conn = self.conn();
        conn.execute(
            "INSERT INTO snippets (trigger_key, trigger, doc, added_at) VALUES (?1, ?2, ?3, ?4)",
            params![s.key, s.trigger, doc, now()],
        )
        .map_err(|e| map_write_error(e, &s.trigger))?;
        Ok(conn.last_insert_rowid())
    }

    /// Replaces a snippet's trigger and text. Refuses a trigger that another snippet already has.
    pub fn update_snippet(&self, id: i64, s: &NewSnippet) -> anyhow::Result<()> {
        let doc = serde_json::to_string(&s.doc)?;
        let changed = self
            .conn()
            .execute(
                "UPDATE snippets SET trigger_key = ?1, trigger = ?2, doc = ?3 WHERE id = ?4",
                params![s.key, s.trigger, doc, id],
            )
            .map_err(|e| map_write_error(e, &s.trigger))?;
        if changed == 0 {
            bail!("That snippet no longer exists.");
        }
        Ok(())
    }

    /// Deletes a snippet; an id that is already gone is not an error.
    pub fn remove_snippet(&self, id: i64) -> anyhow::Result<()> {
        self.conn().execute("DELETE FROM snippets WHERE id = ?1", params![id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snippets::{Block, Doc, Inline, NewSnippet};

    fn doc(text: &str) -> Doc {
        Doc {
            content: vec![Block::Paragraph {
                content: vec![Inline::Text { text: text.to_string(), marks: vec![] }],
            }],
        }
    }

    fn new(trigger: &str, text: &str) -> NewSnippet {
        NewSnippet::new(trigger, doc(text)).unwrap()
    }

    fn triggers(s: &Store) -> Vec<String> {
        s.snippets().unwrap().into_iter().map(|x| x.trigger).collect()
    }

    #[test]
    fn add_then_list() {
        let s = Store::open_in_memory().unwrap();
        s.add_snippet(&new("my sig", "Best, Kevin")).unwrap();
        let id = s.add_snippet(&new("my email", "kevin@example.com")).unwrap();
        let all = s.snippets().unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].trigger, "my email");
        assert_eq!(all[0].id, id);
        assert_eq!(all[0].doc, doc("kevin@example.com"));
        assert_eq!(all[1].trigger, "my sig");
    }

    #[test]
    fn duplicate_is_refused_ignoring_case_and_punctuation() {
        let s = Store::open_in_memory().unwrap();
        s.add_snippet(&new("my email", "a")).unwrap();
        let err = s.add_snippet(&new("My Email.", "b")).unwrap_err().to_string();
        assert!(err.contains("already exists in your snippets"), "{err}");
        assert_eq!(err, "\"My Email.\" already exists in your snippets.");
        assert_eq!(s.snippets().unwrap().len(), 1);
    }

    #[test]
    fn update_changes_trigger_and_doc_and_allows_same_key_on_itself() {
        let s = Store::open_in_memory().unwrap();
        let id = s.add_snippet(&new("my email", "a")).unwrap();
        s.update_snippet(id, &new("My Email!", "b")).unwrap();
        s.update_snippet(id, &new("work email", "c")).unwrap();
        let all = s.snippets().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].trigger, "work email");
        assert_eq!(all[0].doc, doc("c"));
    }

    #[test]
    fn update_to_another_snippets_trigger_is_refused() {
        let s = Store::open_in_memory().unwrap();
        s.add_snippet(&new("my email", "a")).unwrap();
        let id = s.add_snippet(&new("my sig", "b")).unwrap();
        let err = s.update_snippet(id, &new("my email.", "c")).unwrap_err().to_string();
        assert_eq!(err, "\"my email.\" already exists in your snippets.");
        assert_eq!(triggers(&s), vec!["my email", "my sig"]);
    }

    #[test]
    fn update_missing_snippet_is_an_error() {
        let s = Store::open_in_memory().unwrap();
        let err = s.update_snippet(99, &new("x1", "a")).unwrap_err().to_string();
        assert_eq!(err, "That snippet no longer exists.");
    }

    #[test]
    fn remove_deletes() {
        let s = Store::open_in_memory().unwrap();
        let id = s.add_snippet(&new("my email", "a")).unwrap();
        s.remove_snippet(id).unwrap();
        assert!(s.snippets().unwrap().is_empty());
        s.remove_snippet(id).unwrap();
    }

    #[test]
    fn unparseable_doc_row_is_skipped() {
        let s = Store::open_in_memory().unwrap();
        s.conn()
            .execute(
                "INSERT INTO snippets (trigger_key, trigger, doc, added_at) VALUES ('bad', 'bad', 'not json', 1)",
                [],
            )
            .unwrap();
        s.add_snippet(&new("good one", "a")).unwrap();
        assert_eq!(triggers(&s), vec!["good one"]);
    }
}
