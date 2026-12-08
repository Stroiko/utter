//! What happens around a finished dictation: stats, word fixes, saved audio.

mod edit;
mod stats;

pub use edit::replace_word;
pub use stats::{day_streak, local_day, Stats};
