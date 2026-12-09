//! "Your usage": totals, speed, fixes, streaks, the calendar and where you dictate.

use std::collections::HashMap;

use serde::Serialize;

use super::voice::removed_words;
use super::{app_label, weekday, InsightRow};
use crate::history::{day_streak, local_day};

/// Average typing speed the WPM tile compares against.
const TYPING_WPM: f32 = 40.0;
/// Words in a typical novel.
const NOVEL_WORDS: f32 = 90_000.0;
/// Weeks shown in the streak calendar.
const CALENDAR_WEEKS: i64 = 22;
/// Apps listed by name before the rest become "Other apps".
const TOP_APPS: usize = 5;
const DAY: i64 = 86_400;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Usage {
    pub dictations: u32,
    pub total_words: u64,
    /// Same as the Home stats: words ÷ audio minutes, `None` under a minute of audio.
    pub wpm: Option<u32>,
    /// `wpm` ÷ 40 (typing), one decimal.
    pub times_faster: Option<f32>,
    /// Words in the last 30 days, and the 30 before that.
    pub words_30d: u64,
    pub words_prev_30d: u64,
    /// Change from the previous 30 days, in %. `None` when there were no words then.
    pub change_pct: Option<i32>,
    /// Total words ÷ 90 000, one decimal.
    pub novels: f32,
    /// Words you replaced when fixing dictations.
    pub words_corrected: u32,
    pub dictionary_words: u32,
    pub streak_days: u32,
    pub longest_streak: u32,
    /// Local day number of the calendar's first cell (always a Sunday).
    pub calendar_start: i64,
    /// Local day number of today (the calendar's last cell).
    pub today: i64,
    /// Words per day from `calendar_start` to `today`, inclusive.
    pub calendar: Vec<u32>,
    /// Top apps by words, then "Other apps".
    pub apps: Vec<AppShare>,
    pub apps_used: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppShare {
    pub label: String,
    pub words: u64,
    /// Share of all words, rounded.
    pub pct: u32,
}

fn one_decimal(x: f32) -> f32 {
    (x * 10.0).round() / 10.0
}

/// Longest run of consecutive days. `days`: distinct, any order.
fn longest_run(days: &[i64]) -> u32 {
    let mut sorted = days.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let (mut best, mut run) = (0u32, 0u32);
    let mut prev: Option<i64> = None;
    for d in sorted {
        run = if prev == Some(d - 1) { run + 1 } else { 1 };
        best = best.max(run);
        prev = Some(d);
    }
    best
}

fn apps(rows: &[InsightRow], total_words: u64) -> (Vec<AppShare>, u32) {
    let mut by_app: HashMap<String, u64> = HashMap::new();
    for r in rows {
        *by_app.entry(app_label(r.app.as_deref())).or_default() += r.words as u64;
    }
    let used = by_app.len() as u32;
    if total_words == 0 {
        return (Vec::new(), used);
    }
    let mut list: Vec<(String, u64)> = by_app.into_iter().filter(|(_, w)| *w > 0).collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let pct = |w: u64| ((w as f64) * 100.0 / total_words as f64).round() as u32;
    let mut shares: Vec<AppShare> = list.iter().take(TOP_APPS).map(|(l, w)| AppShare { label: l.clone(), words: *w, pct: pct(*w) }).collect();
    let rest: u64 = list.iter().skip(TOP_APPS).map(|(_, w)| w).sum();
    if rest > 0 {
        shares.push(AppShare { label: "Other apps".into(), words: rest, pct: pct(rest) });
    }
    (shares, used)
}

pub(super) fn compute(rows: &[InsightRow], dictionary_words: u32, now: i64, tz: i32) -> Usage {
    let total_words: u64 = rows.iter().map(|r| r.words as u64).sum();
    let audio_ms: u64 = rows.iter().map(|r| r.audio_ms).sum();
    let wpm = (audio_ms >= 60_000).then(|| ((total_words as f64) / (audio_ms as f64 / 60_000.0)).round() as u32);

    let words_between = |from: i64, to: i64| rows.iter().filter(|r| r.created_at > from && r.created_at <= to).map(|r| r.words as u64).sum::<u64>();
    let words_30d = words_between(now - 30 * DAY, now);
    let words_prev_30d = words_between(now - 60 * DAY, now - 30 * DAY);
    let change_pct = (words_prev_30d > 0).then(|| (((words_30d as f64 - words_prev_30d as f64) / words_prev_30d as f64) * 100.0).round() as i32);

    let words_corrected = rows.iter().filter_map(|r| r.corrected.as_deref().map(|c| removed_words(&r.text, c).len() as u32)).sum();

    let mut days: Vec<i64> = rows.iter().map(|r| local_day(r.created_at, tz)).collect();
    days.sort_unstable_by(|a, b| b.cmp(a));
    days.dedup();
    let today = local_day(now, tz);

    let calendar_start = today - weekday(today) as i64 - (CALENDAR_WEEKS - 1) * 7;
    let mut calendar = vec![0u32; (today - calendar_start + 1) as usize];
    for r in rows {
        let d = local_day(r.created_at, tz);
        if (calendar_start..=today).contains(&d) {
            calendar[(d - calendar_start) as usize] += r.words;
        }
    }

    let (apps, apps_used) = apps(rows, total_words);

    Usage {
        dictations: rows.len() as u32,
        total_words,
        wpm,
        times_faster: wpm.map(|w| one_decimal(w as f32 / TYPING_WPM)),
        words_30d,
        words_prev_30d,
        change_pct,
        novels: one_decimal(total_words as f32 / NOVEL_WORDS),
        words_corrected,
        dictionary_words,
        streak_days: day_streak(&days, today),
        longest_streak: longest_run(&days),
        calendar_start,
        today,
        calendar,
        apps,
        apps_used,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::row;
    use super::super::weekday;
    use super::*;
    use crate::store::{NewDictation, Store};

    const NOW: i64 = 1_796_688_000 + 12 * 3600; // 2026-12-08 12:00 UTC

    #[test]
    fn totals_match_home_stats() {
        let s = Store::open_in_memory().unwrap();
        let mut rows = Vec::new();
        for (i, (text, ms)) in [("one two three", 30_000u64), ("four five six seven", 45_000)].into_iter().enumerate() {
            let at = NOW - i as i64 * DAY;
            s.add_dictation(&NewDictation { created_at: at, text, app: None, audio_ms: ms, asr_ms: 1, pasted: true, spoken: None }).unwrap();
            rows.push(InsightRow { audio_ms: ms, ..row(at, text, None) });
        }
        let home = s.stats(NOW, 0).unwrap();
        let u = compute(&rows, 0, NOW, 0);
        assert_eq!(u.total_words, home.total_words);
        assert_eq!(u.wpm, home.wpm);
        assert_eq!(u.streak_days, home.streak_days);
        assert_eq!(u.wpm, Some(6));
        assert_eq!(u.times_faster, Some(0.2));
    }

    #[test]
    fn change_pct_rolling_30_days() {
        let rows = vec![row(NOW - DAY, "a b c d", None), row(NOW - 40 * DAY, "a b", None), row(NOW - 90 * DAY, "a b c d e f", None)];
        let u = compute(&rows, 0, NOW, 0);
        assert_eq!((u.words_30d, u.words_prev_30d), (4, 2));
        assert_eq!(u.change_pct, Some(100));
    }

    #[test]
    fn longest_streak_finds_longest_run() {
        assert_eq!(longest_run(&[1, 2, 3, 7, 8, 10]), 3);
        assert_eq!(longest_run(&[]), 0);
        let rows: Vec<_> = [0, 1, 2, 3, 10, 11].iter().map(|d| row(NOW - d * DAY, "x", None)).collect();
        let u = compute(&rows, 0, NOW, 0);
        assert_eq!((u.streak_days, u.longest_streak), (4, 4));
    }

    #[test]
    fn calendar_starts_on_sunday_and_ends_today() {
        let rows = vec![row(NOW, "a b", None), row(NOW - 2 * DAY, "c", None), row(NOW - 400 * DAY, "old", None)];
        let u = compute(&rows, 0, NOW, 0);
        assert_eq!(weekday(u.calendar_start), 0);
        assert_eq!(u.calendar_start + u.calendar.len() as i64 - 1, u.today);
        assert_eq!(*u.calendar.last().unwrap(), 2);
        assert_eq!(u.calendar[u.calendar.len() - 3], 1);
        assert_eq!(u.calendar.iter().sum::<u32>(), 3, "old dictations fall outside the calendar");
    }

    #[test]
    fn apps_top5_then_other() {
        let apps = ["a.exe", "b.exe", "c.exe", "d.exe", "e.exe", "f.exe", "g.exe"];
        let mut rows = Vec::new();
        for (i, app) in apps.iter().enumerate() {
            let text = vec!["w"; 10 - i].join(" ");
            rows.push(row(NOW, &text, Some(app)));
        }
        let u = compute(&rows, 0, NOW, 0);
        let labels: Vec<_> = u.apps.iter().map(|a| a.label.as_str()).collect();
        assert_eq!(labels, vec!["A", "B", "C", "D", "E", "Other apps"]);
        assert_eq!(u.apps[5].words, 4 + 5);
        assert_eq!(u.apps_used, 7);
        assert_eq!(u.apps[0].pct, 20); // 10 of 49
    }

    #[test]
    fn apps_group_missing_app() {
        let rows = vec![row(NOW, "a b", None), row(NOW, "c", Some("")), row(NOW, "d", Some("slack.exe"))];
        let u = compute(&rows, 0, NOW, 0);
        assert_eq!(u.apps[0], AppShare { label: "Unknown app".into(), words: 3, pct: 75 });
        assert_eq!(u.apps[1].label, "Slack");
    }

    #[test]
    fn counts_corrected_words_and_novels() {
        let mut r = row(NOW, "ship the reducibility build", None);
        r.corrected = Some("ship the Medusa build".into());
        let u = compute(&[r], 7, NOW, 0);
        assert_eq!(u.words_corrected, 1);
        assert_eq!(u.dictionary_words, 7);
        assert_eq!(u.novels, 0.0);
    }
}
