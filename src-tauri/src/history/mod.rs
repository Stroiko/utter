//! What happens around a finished dictation: stats, word fixes, saved audio.

mod edit;
pub(crate) mod record;
mod retention;
mod stats;

pub(crate) use edit::strip_edges;
pub use edit::{apply_correction, fix_word, mark_for_testing, replace_word, set_corrected_text, SNIPPET_ROW};
pub use record::{record, Finished};
pub use retention::{delete, purge_audio, turn_off_audio, AUDIO_RETENTION_SECS};
pub use stats::{day_streak, local_day, Stats};
