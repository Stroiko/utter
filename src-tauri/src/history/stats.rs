//! Home page stats: total words, words per minute, day streak.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stats {
    pub total_words: u64,
    /// Total words ÷ total minutes of audio. `None` until there's a minute of audio.
    pub wpm: Option<u32>,
    pub streak_days: u32,
}

/// The local calendar day number of a unix time. `tz_offset_min` is minutes east of UTC.
pub fn local_day(unix_secs: i64, tz_offset_min: i32) -> i64 {
    (unix_secs + tz_offset_min as i64 * 60).div_euclid(86_400)
}

/// Consecutive days with a dictation, ending today, or ending yesterday when there's none today
/// yet (the streak isn't broken until a whole day passes). `days_desc`: distinct days, newest first.
pub fn day_streak(days_desc: &[i64], today: i64) -> u32 {
    let mut expected = match days_desc.first() {
        Some(&d) if d == today || d == today - 1 => d,
        _ => return 0,
    };
    let mut streak = 0;
    for &d in days_desc {
        if d != expected {
            break;
        }
        streak += 1;
        expected -= 1;
    }
    streak
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{NewDictation, Store};

    #[test]
    fn streak_counts_consecutive_days_ending_today() {
        assert_eq!(day_streak(&[10, 9, 8, 6], 10), 3);
    }

    #[test]
    fn streak_survives_until_today_has_a_dictation() {
        assert_eq!(day_streak(&[9, 8], 10), 2);
    }

    #[test]
    fn streak_breaks_after_a_missed_day() {
        assert_eq!(day_streak(&[8, 7], 10), 0);
        assert_eq!(day_streak(&[], 10), 0);
    }

    #[test]
    fn local_day_splits_at_local_midnight() {
        // 2026-12-08 00:00 UTC
        let midnight_utc = 1_796_688_000;
        // UTC-5: local midnight is 05:00 UTC.
        assert_ne!(local_day(midnight_utc + 4 * 3600 + 59 * 60, -300), local_day(midnight_utc + 5 * 3600 + 60, -300));
        assert_eq!(local_day(midnight_utc + 5 * 3600 + 60, -300), local_day(midnight_utc + 20 * 3600, -300));
        // UTC+1: local midnight is 23:00 UTC the day before.
        assert_ne!(local_day(midnight_utc - 3600 - 60, 60), local_day(midnight_utc - 3600 + 60, 60));
    }

    fn add(s: &Store, at: i64, words: usize, audio_ms: u64) {
        let text = vec!["w"; words].join(" ");
        s.add_dictation(&NewDictation { created_at: at, text: &text, app: None, audio_ms, asr_ms: 1, pasted: true, spoken: None }).unwrap();
    }

    #[test]
    fn stats_totals_and_wpm() {
        let s = Store::open_in_memory().unwrap();
        add(&s, 1_000, 30, 30_000);
        assert_eq!(s.stats(1_000, 0).unwrap().wpm, None, "under a minute of audio");
        add(&s, 2_000, 90, 60_000);
        let st = s.stats(2_000, 0).unwrap();
        assert_eq!(st.total_words, 120);
        assert_eq!(st.wpm, Some(80));
        assert_eq!(st.streak_days, 1);
    }

    #[test]
    fn stats_on_empty_history() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.stats(1_000, 0).unwrap(), Stats { total_words: 0, wpm: None, streak_days: 0 });
    }
}
