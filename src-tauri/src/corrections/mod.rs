//! Learn from corrections: notice when the user retypes a word Utter just pasted, check that the
//! word fixes what the model heard, and offer to add it to the dictionary.

mod diff;
mod span;

pub use diff::{find_correction, Correction};
pub use span::{anchor, locate, Anchors};
