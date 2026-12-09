//! Finding spoken trigger phrases in a dictation transcript.

use std::ops::Range;

/// A trigger found in a transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// Byte range of the matched words in the transcript (a possessive ending is not included).
    pub range: Range<usize>,
    /// Position of the matching trigger in the `keys` slice given to `find`.
    pub index: usize,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '\'' | '’')
}

/// Splits text into words, each with its byte range and lower-cased form.
fn tokenise(text: &str) -> Vec<(Range<usize>, String)> {
    let mut words = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        match (is_word_char(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                words.push((s..i, text[s..i].to_lowercase()));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        words.push((s..text.len(), text[s..].to_lowercase()));
    }
    words
}

/// Lower-cased words joined by one space. A word is a run of letters, digits, `_`, `'` or `’`;
/// everything else (spaces, punctuation, hyphens) separates words. Empty when there are no words.
pub fn trigger_key(trigger: &str) -> String {
    let words: Vec<String> = tokenise(trigger).into_iter().map(|(_, w)| w).collect();
    words.join(" ")
}

/// How many bytes of a possessive ending (`'s` / `’s`) `word` has beyond `base`, if it is
/// exactly `base` plus that ending.
fn possessive_len(word: &str, base: &str) -> Option<usize> {
    let rest = word.strip_prefix(base)?;
    (rest == "'s" || rest == "’s").then_some(rest.len())
}

/// Non-overlapping hits, left to right. At each word the trigger with the most words wins.
/// The last trigger word also matches with a possessive ending (`'s` / `’s`), which is left
/// outside `range`.
pub fn find(transcript: &str, keys: &[String]) -> Vec<Hit> {
    let words = tokenise(transcript);
    let key_words: Vec<Vec<&str>> = keys.iter().map(|k| k.split(' ').filter(|w| !w.is_empty()).collect()).collect();
    let mut hits = Vec::new();
    let mut i = 0;
    while i < words.len() {
        // (word count, key index, end byte)
        let mut best: Option<(usize, usize, usize)> = None;
        for (index, kw) in key_words.iter().enumerate() {
            let n = kw.len();
            if n == 0 || i + n > words.len() || best.is_some_and(|(len, _, _)| len >= n) {
                continue;
            }
            let (head, last) = kw.split_at(n - 1);
            let head_ok = head.iter().zip(&words[i..]).all(|(k, (_, w))| *k == w);
            if !head_ok {
                continue;
            }
            let (range, word) = &words[i + n - 1];
            let end = if word == last[0] {
                range.end
            } else if let Some(p) = possessive_len(word, last[0]) {
                range.end - p
            } else {
                continue;
            };
            best = Some((n, index, end));
        }
        match best {
            Some((n, index, end)) => {
                hits.push(Hit { range: words[i].0.start..end, index });
                i += n;
            }
            None => i += 1,
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hits<'a>(t: &'a str, triggers: &[&str]) -> Vec<(&'a str, usize)> {
        let keys: Vec<String> = triggers.iter().map(|s| trigger_key(s)).collect();
        find(t, &keys).into_iter().map(|h| (&t[h.range], h.index)).collect()
    }

    #[test] fn alone_ignores_case_and_model_punctuation() { assert_eq!(hits("My email.", &["my email"]), vec![("My email", 0)]); }
    #[test] fn punctuation_between_words_is_ignored() { assert_eq!(hits("Send my, email now", &["my email"]), vec![("my, email", 0)]); }
    #[test] fn whole_words_only() {
        assert!(hits("my emails are many", &["my email"]).is_empty());
        assert!(hits("army email", &["my email"]).is_empty());
        assert!(hits("it isn't", &["is"]).is_empty());
    }
    #[test] fn possessive_fires_and_keeps_the_ending() { assert_eq!(hits("my company's plan", &["my company"]), vec![("my company", 0)]); }
    #[test] fn longest_trigger_wins() { assert_eq!(hits("use my email signature", &["my email", "my email signature"]), vec![("my email signature", 1)]); }
    #[test] fn repeated_and_multiple() { assert_eq!(hits("my email and my email", &["my email"]).len(), 2); }
    #[test] fn non_latin_and_emoji_do_not_panic() {
        assert_eq!(hits("Écris à MON ADRESSE 🙂 merci", &["mon adresse"]), vec![("MON ADRESSE", 0)]);
        assert_eq!(hits("送る 私の住所 🙂", &["私の住所"]), vec![("私の住所", 0)]);
    }
    #[test] fn key_normalises() {
        assert_eq!(trigger_key("  My  E-mail. "), "my e mail");
        assert_eq!(trigger_key("?!"), "");
    }
}
