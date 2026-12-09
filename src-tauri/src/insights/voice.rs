//! "Your voice": profile, catchphrase, most used and most corrected word, peak time and place.
//! The profile and peak sentences are templates filled from the numbers, not AI.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::{app_label, weekday, InsightRow};
use crate::history::{local_day, strip_edges};

/// Dictations needed before the peak card shows.
const MIN_FOR_PEAK: usize = 5;
/// Dictations needed before the profile shows.
const MIN_FOR_PROFILE: usize = 10;
/// A catchphrase must turn up in at least this many dictations.
const MIN_PHRASE_DICTATIONS: u32 = 3;
const PHRASE_WORDS: std::ops::RangeInclusive<usize> = 3..=6;

const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// Common English words and fillers left out of "most used word" (and phrases made only of them).
const STOP_WORDS: &[&str] = &[
    "a", "about", "after", "again", "all", "also", "am", "an", "and", "any", "are", "as", "at", "be", "because", "been",
    "before", "being", "but", "by", "can", "could", "did", "do", "does", "doing", "don't", "down", "each", "even", "for",
    "from", "get", "go", "going", "gonna", "got", "had", "has", "have", "having", "he", "her", "here", "him", "his", "how",
    "i", "i'm", "if", "in", "into", "is", "it", "it's", "its", "just", "know", "let", "let's", "like", "make", "me", "more",
    "my", "no", "not", "now", "of", "off", "oh", "ok", "okay", "on", "one", "only", "or", "other", "our", "out", "over",
    "really", "right", "said", "say", "see", "she", "should", "so", "some", "something", "than", "that", "that's", "the",
    "their", "them", "then", "there", "these", "they", "thing", "think", "this", "those", "through", "to", "too", "uh",
    "um", "up", "us", "very", "want", "was", "way", "we", "well", "were", "what", "when", "where", "which", "while", "who",
    "why", "will", "with", "would", "yeah", "yes", "you", "your",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Voice {
    pub profile: Option<Profile>,
    pub catchphrase: Option<String>,
    pub top_word: Option<String>,
    pub top_corrected: Option<String>,
    pub peak: Option<Peak>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Profile {
    /// e.g. "Night Owl Builder"
    pub name: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Peak {
    /// 0 = Sunday.
    pub weekday: u8,
    /// 0–23, local.
    pub hour: u8,
    pub app: Option<String>,
    /// e.g. "Monday at 10pm"
    pub title: String,
    pub summary: String,
}

fn is_stop(w: &str) -> bool {
    STOP_WORDS.binary_search(&w).is_ok()
}

/// Words as typed, punctuation trimmed off the edges; only those with a letter or digit.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace().map(strip_edges).filter(|w| w.chars().any(char::is_alphanumeric))
}

/// Lowercased words (for counting).
pub(crate) fn tokens(text: &str) -> Vec<String> {
    words(text).map(str::to_lowercase).collect()
}

/// Words of `original` (lowercased) that didn't survive into `corrected`: what's left over after
/// the longest common word sequence. A full rewrite removes every original word.
pub(crate) fn removed_words(original: &str, corrected: &str) -> Vec<String> {
    let a = tokens(original);
    let b = tokens(corrected);
    // lcs[i][j] = LCS length of a[i..] and b[j..].
    let mut lcs = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] = if a[i] == b[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut removed) = (0, 0, Vec::new());
    while i < a.len() {
        if j < b.len() && a[i] == b[j] {
            i += 1;
            j += 1;
        } else if j < b.len() && lcs[i][j + 1] >= lcs[i + 1][j] {
            j += 1;
        } else {
            removed.push(a[i].clone());
            i += 1;
        }
    }
    removed
}

/// The most common key; ties go to the alphabetically first.
fn most_common(counts: HashMap<String, u32>) -> Option<String> {
    counts.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0))).map(|(k, _)| k)
}

fn top_word(rows: &[InsightRow]) -> Option<String> {
    let mut counts: HashMap<String, u32> = HashMap::new();
    for r in rows {
        for t in tokens(r.final_text()) {
            if !is_stop(&t) && t.chars().any(char::is_alphabetic) {
                *counts.entry(t).or_default() += 1;
            }
        }
    }
    most_common(counts)
}

fn top_corrected(rows: &[InsightRow]) -> Option<String> {
    let mut counts: HashMap<String, u32> = HashMap::new();
    for r in rows {
        if let Some(c) = &r.corrected {
            for w in removed_words(&r.text, c) {
                *counts.entry(w).or_default() += 1;
            }
        }
    }
    most_common(counts)
}

/// The 3–6-word phrase said in the most dictations (weighted by length), within one sentence.
fn catchphrase(rows: &[InsightRow]) -> Option<String> {
    // key (lowercase) → (dictations seen in, first spelling seen)
    let mut seen: HashMap<String, (u32, String)> = HashMap::new();
    for r in rows {
        let mut in_this: HashSet<String> = HashSet::new();
        for sentence in r.final_text().split(['.', '?', '!', ';', '\n']) {
            let ws: Vec<&str> = words(sentence).collect();
            for n in PHRASE_WORDS {
                for win in ws.windows(n) {
                    let key = win.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>().join(" ");
                    if key.split(' ').all(is_stop) || !in_this.insert(key.clone()) {
                        continue;
                    }
                    seen.entry(key).or_insert_with(|| (0, win.join(" "))).0 += 1;
                }
            }
        }
    }
    seen.into_iter()
        .filter(|(_, (count, _))| *count >= MIN_PHRASE_DICTATIONS)
        .max_by(|(ka, (ca, _)), (kb, (cb, _))| {
            let (na, nb) = (ka.split(' ').count() as u32, kb.split(' ').count() as u32);
            (ca * na).cmp(&(cb * nb)).then(na.cmp(&nb)).then_with(|| kb.cmp(ka))
        })
        .map(|(_, (_, text))| {
            let mut c = text.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        })
}

fn local_slot(at: i64, tz: i32) -> (u8, u8) {
    let local = at + tz as i64 * 60;
    (weekday(local_day(at, tz)), (local.rem_euclid(86_400) / 3_600) as u8)
}

fn hour_12(h: u8) -> String {
    match h {
        0 => "12am".into(),
        12 => "12pm".into(),
        h if h < 12 => format!("{h}am"),
        h => format!("{}pm", h - 12),
    }
}

/// App labels by words, most first, without "Unknown app".
fn apps_by_words<'a>(rows: impl Iterator<Item = &'a InsightRow>) -> Vec<String> {
    let mut by: HashMap<String, u64> = HashMap::new();
    for r in rows.filter(|r| r.app.as_deref().is_some_and(|a| !a.trim().is_empty())) {
        *by.entry(app_label(r.app.as_deref())).or_default() += r.words as u64;
    }
    let mut v: Vec<_> = by.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.into_iter().map(|(l, _)| l).collect()
}

fn peak(rows: &[InsightRow], tz: i32) -> Option<Peak> {
    if rows.len() < MIN_FOR_PEAK {
        return None;
    }
    let mut slots: HashMap<(u8, u8), u32> = HashMap::new();
    for r in rows {
        *slots.entry(local_slot(r.created_at, tz)).or_default() += 1;
    }
    let (weekday, hour) = slots.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))?.0;
    let app = apps_by_words(rows.iter().filter(|r| local_slot(r.created_at, tz) == (weekday, hour))).into_iter().next();
    let title = format!("{} at {}", WEEKDAYS[weekday as usize], hour_12(hour));
    let summary = match &app {
        Some(a) => format!("{title} is when you talk the most, usually in {a}."),
        None => format!("{title} is when you talk the most."),
    };
    Some(Peak { weekday, hour, app, title, summary })
}

fn role(app: Option<&str>) -> &'static str {
    let Some(app) = app.map(str::to_lowercase) else { return "Talker" };
    let any = |names: &[&str]| names.iter().any(|n| app.contains(n));
    if any(&["code", "cursor", "terminal", "claude", "t3", "zed", "idea", "studio", "powershell", "cmd"]) {
        "Builder"
    } else if any(&["slack", "teams", "discord", "whatsapp", "telegram", "signal", "messenger"]) {
        "Messenger"
    } else if any(&["outlook", "word", "notion", "obsidian", "notepad", "onenote", "docs"]) {
        "Writer"
    } else if any(&["chrome", "edge", "firefox", "brave", "opera"]) {
        "Explorer"
    } else {
        "Talker"
    }
}

fn profile(rows: &[InsightRow], peak: Option<&Peak>) -> Option<Profile> {
    if rows.len() < MIN_FOR_PROFILE {
        return None;
    }
    let peak = peak?;
    let (time, when) = match peak.hour {
        5..=10 => ("Early Bird", "in the morning"),
        11..=16 => ("Daytime", "during the day"),
        17..=21 => ("Evening", "in the evening"),
        _ => ("Night Owl", "late at night"),
    };
    let apps = apps_by_words(rows.iter());
    let name = format!("{time} {}", role(apps.first().map(String::as_str)));
    let avg = (rows.iter().map(|r| r.words as u64).sum::<u64>() as f64 / rows.len() as f64).round() as u64;
    let style = match avg {
        0..=14 => "quick notes",
        15..=50 => "full thoughts",
        _ => "long-form explanations",
    };
    let into = match apps.as_slice() {
        [] => String::new(),
        [a] => format!(", mostly into {a}"),
        [a, b, ..] => format!(", mostly into {a} and {b}"),
    };
    let summary = format!("You dictate most {when}{into}. Your dictations average {avg} words: {style}.");
    Some(Profile { name, summary })
}

pub(super) fn compute(rows: &[InsightRow], tz: i32) -> Voice {
    let peak = peak(rows, tz);
    Voice { profile: profile(rows, peak.as_ref()), catchphrase: catchphrase(rows), top_word: top_word(rows), top_corrected: top_corrected(rows), peak }
}

#[cfg(test)]
mod tests {
    use super::super::tests::row;
    use super::*;

    // 2026-12-07 (a Monday) 22:00 UTC
    const MON_10PM: i64 = 1_796_688_000 - 2 * 3600;

    #[test]
    fn stop_words_are_sorted_for_binary_search() {
        assert!(STOP_WORDS.windows(2).all(|w| w[0] < w[1]), "keep STOP_WORDS sorted and unique");
    }

    #[test]
    fn corrected_words_counts_removed_words_only() {
        assert_eq!(removed_words("ship the reducibility build", "Ship the Medusa build."), vec!["reducibility"]);
        assert_eq!(removed_words("a b c", "a b c d"), Vec::<String>::new());
        assert_eq!(removed_words("one two", "totally different words here"), vec!["one", "two"]);
    }

    #[test]
    fn top_word_ignores_case_and_punctuation() {
        let rows = vec![row(0, "Medusa, so medusa.", None), row(0, "MEDUSA build build", None)];
        assert_eq!(top_word(&rows).as_deref(), Some("medusa"));
        assert_eq!(top_word(&[row(0, "the and so um", None)]), None);
    }

    #[test]
    fn top_word_uses_the_corrected_text() {
        let mut r = row(0, "reducibility reducibility", None);
        r.corrected = Some("Medusa Medusa".into());
        assert_eq!(top_word(&[r.clone()]).as_deref(), Some("medusa"));
        assert_eq!(top_corrected(&[r]).as_deref(), Some("reducibility"));
    }

    #[test]
    fn catchphrase_needs_three_dictations() {
        let mut rows = vec![row(0, "Merge it and then what's next?", None), row(0, "ok merge it and then what's next", None)];
        assert_eq!(catchphrase(&rows), None);
        rows.push(row(0, "Done. Merge it and then what's next.", None));
        assert_eq!(catchphrase(&rows).as_deref(), Some("Merge it and then what's next"));
    }

    #[test]
    fn catchphrase_counts_once_per_dictation_and_skips_filler() {
        let rows = vec![row(0, "ship the build. ship the build. ship the build.", None), row(0, "and so it is", None), row(0, "and so it is", None), row(0, "and so it is", None)];
        assert_eq!(catchphrase(&rows), None);
    }

    #[test]
    fn peak_uses_local_time() {
        let rows: Vec<_> = (0..5).map(|_| row(MON_10PM, "x", Some("slack.exe"))).collect();
        let utc = peak(&rows, 0).unwrap();
        assert_eq!((utc.weekday, utc.hour), (1, 22));
        assert_eq!(utc.title, "Monday at 10pm");
        assert_eq!(utc.summary, "Monday at 10pm is when you talk the most, usually in Slack.");
        let plus3 = peak(&rows, 180).unwrap();
        assert_eq!((plus3.weekday, plus3.hour), (2, 1));
        assert!(peak(&rows[..4], 0).is_none());
    }

    #[test]
    fn peak_title_formats_12h() {
        assert_eq!(hour_12(0), "12am");
        assert_eq!(hour_12(9), "9am");
        assert_eq!(hour_12(12), "12pm");
        assert_eq!(hour_12(23), "11pm");
    }

    #[test]
    fn profile_needs_ten_dictations() {
        let rows: Vec<_> = (0..9).map(|_| row(MON_10PM, "x", None)).collect();
        assert!(compute(&rows, 0).profile.is_none());
    }

    #[test]
    fn profile_night_owl_builder() {
        let text = vec!["word"; 20].join(" ");
        let mut rows: Vec<_> = (0..8).map(|_| row(MON_10PM + 3600, &text, Some("T3 Code.exe"))).collect();
        rows.extend((0..2).map(|_| row(MON_10PM + 3600, &text, Some("chrome.exe"))));
        let p = compute(&rows, 0).profile.unwrap();
        assert_eq!(p.name, "Night Owl Builder");
        assert_eq!(p.summary, "You dictate most late at night, mostly into T3 Code and Chrome. Your dictations average 20 words: full thoughts.");
    }
}
