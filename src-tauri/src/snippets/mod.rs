//! Snippets: short triggers that expand into saved, optionally formatted text.

pub mod doc;
pub mod expand;
pub mod matcher;

pub use doc::{Block, Doc, Inline, LinkAttrs, ListItem, Mark, MAX_EXPANSION_LEN};
pub use matcher::{find, trigger_key, Hit};

/// Longest trigger, in characters.
pub const MAX_TRIGGER_LEN: usize = 60;

/// A saved snippet.
#[derive(Debug, Clone, PartialEq)]
pub struct Snippet {
    pub id: i64,
    pub trigger: String,
    pub doc: Doc,
}

/// A snippet ready to save: trimmed trigger, its matching key and a cleaned document.
#[derive(Debug, Clone, PartialEq)]
pub struct NewSnippet {
    pub trigger: String,
    pub key: String,
    pub doc: Doc,
}

impl NewSnippet {
    /// Trims the trigger, builds its key, cleans the doc. Errors:
    /// "Please enter a snippet and its expansion." (empty trigger or expansion),
    /// "Snippets are limited to 60 characters.", "A snippet needs at least one letter or number."
    pub fn new(trigger: &str, doc: Doc) -> anyhow::Result<NewSnippet> {
        let trigger = trigger.trim();
        if trigger.is_empty() {
            anyhow::bail!("Please enter a snippet and its expansion.");
        }
        if trigger.chars().count() > MAX_TRIGGER_LEN {
            anyhow::bail!("Snippets are limited to {MAX_TRIGGER_LEN} characters.");
        }
        if !trigger.chars().any(char::is_alphanumeric) {
            anyhow::bail!("A snippet needs at least one letter or number.");
        }
        let doc = doc.clean()?;
        Ok(NewSnippet { key: trigger_key(trigger), trigger: trigger.to_string(), doc })
    }
}
