//! Which word did the user fix? Compares what Utter pasted with what the span became.

use crate::history::strip_edges;
use crate::store::MAX_WORD_LEN;

/// The user changed `from` (as pasted) to `to` (as typed). Each is 1–3 words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    pub from: String,
    pub to: String,
}

/// Most words a correction may span on either side. More than this is a rewrite, not a fix.
const MAX_WORDS: usize = 3;

fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().map(strip_edges).filter(|w| !w.is_empty()).collect()
}

/// Finds the one place where 1–3 pasted words were replaced by 1–3 different words. `None` for no
/// change, pure insertions or deletions, punctuation-only edits, and rewrites.
pub fn find_correction(pasted: &str, edited: &str) -> Option<Correction> {
    let p = words(pasted);
    let e = words(edited);
    let prefix = p.iter().zip(&e).take_while(|(a, b)| a == b).count();
    let suffix = p[prefix..].iter().rev().zip(e[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();
    let from = &p[prefix..p.len() - suffix];
    let to = &e[prefix..e.len() - suffix];
    if from.is_empty() || to.is_empty() || from.len() > MAX_WORDS || to.len() > MAX_WORDS {
        return None;
    }
    let (from, to) = (from.join(" "), to.join(" "));
    if from == to || to.chars().count() > MAX_WORD_LEN {
        return None;
    }
    Some(Correction { from, to })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(from: &str, to: &str) -> Option<Correction> {
        Some(Correction { from: from.into(), to: to.into() })
    }

    #[test]
    fn single_word_replacement() {
        assert_eq!(find_correction("On the reducibility build.", "On the Medusa build."), c("reducibility", "Medusa"));
    }

    #[test]
    fn punctuation_kept_out_of_the_word() {
        assert_eq!(find_correction("ask siobin, then", "ask Siobhan, then"), c("siobin", "Siobhan"));
    }

    #[test]
    fn case_fix_counts() {
        assert_eq!(find_correction("the medusa build", "the Medusa build"), c("medusa", "Medusa"));
    }

    #[test]
    fn two_words_into_one() {
        assert_eq!(find_correction("run cube control now", "run kubectl now"), c("cube control", "kubectl"));
    }

    #[test]
    fn change_at_the_very_start_or_end() {
        assert_eq!(find_correction("tori is great", "Tauri is great"), c("tori", "Tauri"));
        assert_eq!(find_correction("I use tori.", "I use Tauri."), c("tori", "Tauri"));
    }

    #[test]
    fn no_change_is_none() {
        assert_eq!(find_correction("a b c", "a b c"), None);
    }

    #[test]
    fn insertion_only_is_none() {
        assert_eq!(find_correction("a b", "a x b"), None);
    }

    #[test]
    fn deletion_only_is_none() {
        assert_eq!(find_correction("a x b", "a b"), None);
    }

    #[test]
    fn rewrite_is_none() {
        assert_eq!(find_correction("one two three four five", "one six seven eight nine"), None);
    }

    #[test]
    fn punctuation_only_change_is_none() {
        assert_eq!(find_correction("Ship it", "Ship it."), None);
    }

    #[test]
    fn overlong_replacement_is_none() {
        let long = "x".repeat(61);
        assert_eq!(find_correction("a b c", &format!("a {long} c")), None);
    }
}
