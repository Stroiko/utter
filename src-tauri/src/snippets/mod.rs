//! Snippets: short triggers that expand into saved, optionally formatted text.

pub mod doc;
pub mod matcher;

pub use doc::{Block, Doc, Inline, LinkAttrs, ListItem, Mark, MAX_EXPANSION_LEN};
pub use matcher::{find, trigger_key, Hit};
