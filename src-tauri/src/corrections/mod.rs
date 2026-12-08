//! Learn from corrections: notice when the user retypes a word Utter just pasted, check that the
//! word fixes what the model heard, and offer to add it to the dictionary.

mod diff;
mod session;
mod sound;
mod span;
pub mod suggest;
pub mod uia;
pub mod watcher;

pub use diff::{find_correction, Correction};
pub use session::{Field, Session, Step, POLL_EVERY, WATCH_FOR};
pub use sound::sounds_alike;
pub use span::{anchor, locate, Anchors};
pub use suggest::Suggestions;
pub use watcher::{Declined, Suggestion, WatchRequest, Watcher, MAX_CHECK_SAMPLES};
