//! What happens around a finished dictation: stats, word fixes, saved audio.

mod edit;
pub(crate) mod record;
mod retention;
mod stats;

pub use edit::replace_word;
pub use record::{record, Finished};
pub use retention::{delete, purge_audio, turn_off_audio, AUDIO_RETENTION_SECS};
pub use stats::{day_streak, local_day, Stats};
