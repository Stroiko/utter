//! Fixing one misheard word in a dictation.

use anyhow::{anyhow, bail};

use crate::store::{HistoryEntry, Store, WordSource};

/// Why a dictation that used a snippet can't be fixed, corrected, retried or marked for testing.
pub const SNIPPET_ROW: &str = "This dictation used a snippet, so it can't be edited.";

fn entry(store: &Store, id: i64) -> anyhow::Result<HistoryEntry> {
    store.dictation(id)?.ok_or_else(|| anyhow!("That dictation no longer exists"))
}

/// Like `entry`, but refuses a snippet row.
fn editable(store: &Store, id: i64) -> anyhow::Result<HistoryEntry> {
    let e = entry(store, id)?;
    if e.snippet {
        bail!(SNIPPET_ROW);
    }
    Ok(e)
}

/// Fixes word `index` of the dictation's current text (corrected, else original), saves the
/// corrected text, and adds the new word to the dictionary as "from history".
pub fn fix_word(store: &Store, id: i64, index: usize, replacement: &str) -> anyhow::Result<HistoryEntry> {
    let e = editable(store, id)?;
    let current = e.corrected.as_deref().unwrap_or(&e.text);
    let (text, word) = replace_word(current, index, replacement).ok_or_else(|| anyhow!("Type the word it should have been"))?;
    store.add_word(&word, WordSource::History)?;
    store.set_corrected(id, &text)?;
    entry(store, id)
}

/// Applies a fix the user made in another app ("reducibility" → "Medusa") to the dictation's
/// current text: the first run of words matching `from` becomes `to`, keeping the punctuation
/// around it. Text that no longer contains `from` is left as it is.
pub fn apply_correction(store: &Store, id: i64, from: &str, to: &str) -> anyhow::Result<HistoryEntry> {
    let e = editable(store, id)?;
    let current = e.corrected.as_deref().unwrap_or(&e.text);
    let from: Vec<&str> = from.split_whitespace().collect();
    let tokens: Vec<&str> = current.split_whitespace().collect();
    let to = to.trim();
    if from.is_empty() || to.is_empty() || from.len() > tokens.len() {
        return Ok(e);
    }
    let Some(i) = (0..=tokens.len() - from.len()).find(|&i| from.iter().enumerate().all(|(k, w)| strip_edges(tokens[i + k]) == *w)) else {
        return Ok(e);
    };
    let first = tokens[i];
    let last = tokens[i + from.len() - 1];
    let lead = &first[..first.len() - first.trim_start_matches(is_leading_punct).len()];
    let trail = &last[last.trim_end_matches(is_trailing_punct).len()..];
    let replacement = format!("{lead}{to}{trail}");
    let mut words: Vec<&str> = tokens[..i].to_vec();
    words.push(&replacement);
    words.extend_from_slice(&tokens[i + from.len()..]);
    store.set_corrected(id, &words.join(" "))?;
    entry(store, id)
}

/// Saves the user's own version of the text (e.g. "Keep" on a Retry result).
pub fn set_corrected_text(store: &Store, id: i64, text: &str) -> anyhow::Result<HistoryEntry> {
    let text = text.trim();
    if text.is_empty() {
        bail!("The text can't be empty");
    }
    editable(store, id)?;
    store.set_corrected(id, text)?;
    entry(store, id)
}

/// Marks or unmarks a clip for the real-voice test set. Marking needs saved audio and the exact
/// words spoken (`reference`), which become the corrected text.
pub fn mark_for_testing(store: &Store, id: i64, on: bool, reference: Option<&str>) -> anyhow::Result<HistoryEntry> {
    let e = entry(store, id)?;
    if on {
        if e.snippet {
            bail!(SNIPPET_ROW);
        }
        if !e.has_audio {
            bail!("Turn on audio saving to use this clip for testing");
        }
        let reference = reference.map(str::trim).filter(|r| !r.is_empty()).ok_or_else(|| anyhow!("Type exactly what you said"))?;
        store.set_corrected(id, reference)?;
    }
    store.set_for_testing(id, on)?;
    entry(store, id)
}

/// Punctuation that can open a word but isn't part of it. Symbols like `.` `#` `+` are left alone so
/// ".NET", "C#" and "C++" survive.
fn is_leading_punct(c: char) -> bool {
    matches!(c, '"' | '\'' | '(' | '[' | '{' | '“' | '‘')
}

/// Punctuation that can close a word but isn't part of it (sentence marks, closing quotes).
fn is_trailing_punct(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'' | ')' | ']' | '}' | '”' | '’')
}

pub(crate) fn strip_edges(s: &str) -> &str {
    s.trim_start_matches(is_leading_punct).trim_end_matches(is_trailing_punct)
}

/// Replaces the `index`-th whitespace-separated word of `text`, keeping the punctuation around it
/// ("reducibility," → "Medusa,"). Returns the new text (words joined by single spaces) and the word
/// to add to the dictionary (the replacement without surrounding punctuation). `None` when `index`
/// is out of range or the replacement has no letters or digits left.
pub fn replace_word(text: &str, index: usize, replacement: &str) -> Option<(String, String)> {
    let dictionary_word = strip_edges(replacement.trim()).trim();
    if dictionary_word.is_empty() {
        return None;
    }
    let mut words: Vec<String> = text.split_whitespace().map(String::from).collect();
    let token = words.get(index)?;
    let core = strip_edges(token);
    let new_token = if core.is_empty() {
        dictionary_word.to_string()
    } else {
        let start = token.len() - token.trim_start_matches(is_leading_punct).len();
        format!("{}{}{}", &token[..start], dictionary_word, &token[start + core.len()..])
    };
    words[index] = new_token;
    Some((words.join(" "), dictionary_word.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{NewDictation, Store, WordSource};

    fn store_with(text: &str) -> (Store, i64) {
        let s = Store::open_in_memory().unwrap();
        let id = s.add_dictation(&NewDictation { created_at: 1, text, app: None, audio_ms: 1, asr_ms: 1, pasted: true, spoken: None }).unwrap();
        (s, id)
    }

    #[test]
    fn fix_word_updates_corrected_text_and_adds_history_word() {
        let (s, id) = store_with("Review the reducibility build.");
        let e = fix_word(&s, id, 2, "Medusa").unwrap();
        assert_eq!(e.corrected.as_deref(), Some("Review the Medusa build."));
        assert_eq!(e.text, "Review the reducibility build.", "original kept");
        let w = &s.words().unwrap()[0];
        assert_eq!((w.word.as_str(), w.source), ("Medusa", WordSource::History));
        // A second fix builds on the corrected text.
        let e = fix_word(&s, id, 0, "Check").unwrap();
        assert_eq!(e.corrected.as_deref(), Some("Check the Medusa build."));
    }

    #[test]
    fn apply_correction_replaces_first_matching_words_only() {
        let (s, id) = store_with("(reducibility) and reducibility.");
        let e = apply_correction(&s, id, "reducibility", "Medusa").unwrap();
        assert_eq!(e.corrected.as_deref(), Some("(Medusa) and reducibility."));
        let e = apply_correction(&s, id, "and reducibility", "Claude Code").unwrap();
        assert_eq!(e.corrected.as_deref(), Some("(Medusa) Claude Code."), "multi-word, trailing punctuation kept");
        let e = apply_correction(&s, id, "missing", "X").unwrap();
        assert_eq!(e.corrected.as_deref(), Some("(Medusa) Claude Code."), "no match: unchanged");
        assert!(s.words().unwrap().is_empty(), "the caller adds the dictionary word");
    }

    #[test]
    fn fix_word_errors_for_unknown_row_or_bad_index() {
        let (s, id) = store_with("a b");
        assert!(fix_word(&s, id + 1, 0, "x").is_err());
        assert!(fix_word(&s, id, 5, "x").is_err());
        assert!(s.words().unwrap().is_empty());
    }

    #[test]
    fn mark_for_testing_needs_audio_and_reference() {
        let (s, id) = store_with("raw");
        let err = mark_for_testing(&s, id, true, Some("what I said")).unwrap_err();
        assert!(err.to_string().contains("Turn on audio saving"), "{err}");
        s.set_audio_file(id, Some("1.wav")).unwrap();
        assert!(mark_for_testing(&s, id, true, Some("   ")).is_err());
        let e = mark_for_testing(&s, id, true, Some(" what I said ")).unwrap();
        assert!(e.for_testing);
        assert_eq!(e.corrected.as_deref(), Some("what I said"));
        let e = mark_for_testing(&s, id, false, None).unwrap();
        assert!(!e.for_testing);
        assert_eq!(e.corrected.as_deref(), Some("what I said"), "unmarking keeps the text");
    }

    #[test]
    fn set_corrected_text_rejects_blank() {
        let (s, id) = store_with("raw");
        assert!(set_corrected_text(&s, id, "  ").is_err());
        assert_eq!(set_corrected_text(&s, id, " fixed ").unwrap().corrected.as_deref(), Some("fixed"));
    }

    fn pair(a: &str, b: &str) -> Option<(String, String)> {
        Some((a.to_string(), b.to_string()))
    }

    #[test]
    fn replace_word_keeps_surrounding_punctuation() {
        assert_eq!(replace_word("On the reducibility, because", 2, "Medusa"), pair("On the Medusa, because", "Medusa"));
        assert_eq!(replace_word("(tori) works.", 0, "Tauri"), pair("(Tauri) works.", "Tauri"));
        assert_eq!(replace_word("Ask siobin.", 1, " Siobhan. "), pair("Ask Siobhan.", "Siobhan"));
    }

    #[test]
    fn replace_word_keeps_symbols_that_are_part_of_tech_names() {
        assert_eq!(replace_word("I write see plus plus", 2, "C++"), pair("I write C++ plus plus", "C++"));
        assert_eq!(replace_word("use c#.", 1, "C#"), pair("use C#.", "C#"));
        assert_eq!(replace_word("built on dot net", 2, ".NET"), pair("built on .NET net", ".NET"));
        assert_eq!(replace_word("in c++, mostly", 1, "C++"), pair("in C++, mostly", "C++"));
    }

    #[test]
    fn replace_word_allows_multi_word_replacement() {
        assert_eq!(replace_word("cloud code rocks", 0, "Claude Code"), pair("Claude Code code rocks", "Claude Code"));
    }

    #[test]
    fn replace_word_keeps_apostrophes_and_hyphens_inside_the_replacement() {
        assert_eq!(replace_word("use kubectl now", 1, "kube-ctl's"), pair("use kube-ctl's now", "kube-ctl's"));
    }

    #[test]
    fn replace_word_rejects_out_of_range_and_blank() {
        assert_eq!(replace_word("a b", 9, "x"), None);
        assert_eq!(replace_word("a b", 0, " ,, "), None);
        assert_eq!(replace_word("", 0, "x"), None);
    }

    #[test]
    fn replace_word_normalizes_spacing_to_single_spaces() {
        assert_eq!(replace_word("one  two\nthree", 1, "2"), pair("one 2 three", "2"));
    }

    #[test]
    fn snippet_rows_refuse_fixes() {
        let s = Store::open_in_memory().unwrap();
        let id = s.add_dictation(&NewDictation { created_at: 1, text: "me@example.com", app: None, audio_ms: 1, asr_ms: 1, pasted: true, spoken: Some("My email.") }).unwrap();
        s.set_audio_file(id, Some("1.wav")).unwrap();
        let before = s.dictation(id).unwrap().unwrap();
        assert_eq!(fix_word(&s, id, 0, "x").unwrap_err().to_string(), SNIPPET_ROW);
        assert_eq!(set_corrected_text(&s, id, "x").unwrap_err().to_string(), SNIPPET_ROW);
        assert_eq!(mark_for_testing(&s, id, true, Some("x")).unwrap_err().to_string(), SNIPPET_ROW);
        assert_eq!(apply_correction(&s, id, "me", "x").unwrap_err().to_string(), SNIPPET_ROW);
        assert_eq!(s.dictation(id).unwrap().unwrap(), before, "row unchanged");
        assert!(s.words().unwrap().is_empty(), "dictionary unchanged");
        // Un-marking is still allowed.
        s.set_for_testing(id, true).unwrap();
        assert!(!mark_for_testing(&s, id, false, None).unwrap().for_testing);
    }
}
