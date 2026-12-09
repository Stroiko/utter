//! Snippets: short triggers that expand into saved, optionally formatted text.

pub mod doc;

pub use doc::{Block, Doc, Inline, LinkAttrs, ListItem, Mark, MAX_EXPANSION_LEN};
