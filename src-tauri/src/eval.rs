//! Word error counting for the benchmarks (`examples/bench_real.rs`, `examples/bench_long.rs`).

/// Lowercases, strips punctuation around each word (apostrophes and hyphens inside a word stay),
/// and splits on whitespace.
pub fn normalize_words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| w.trim_matches(|c: char| c.is_ascii_punctuation() || c == '“' || c == '”' || c == '‘' || c == '’').to_lowercase())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Word-level edit distance between `reference` and `hypothesis` after normalizing, and the
/// number of reference words: `(edits, reference_words)`.
pub fn word_errors(reference: &str, hypothesis: &str) -> (usize, usize) {
    let r = normalize_words(reference);
    (word_edits(&r, &normalize_words(hypothesis)), r.len())
}

/// Word-level edit distance between two lists of words, compared exactly as given.
pub fn word_edits(reference: &[String], hypothesis: &[String]) -> usize {
    let (r, h) = (reference, hypothesis);
    let mut prev: Vec<usize> = (0..=h.len()).collect();
    for (i, rw) in r.iter().enumerate() {
        let mut cur = vec![i + 1; h.len() + 1];
        for (j, hw) in h.iter().enumerate() {
            let sub = prev[j] + usize::from(rw != hw);
            cur[j + 1] = sub.min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[h.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_texts_have_no_errors() {
        assert_eq!(word_errors("Ship the Medusa build.", "ship the medusa build"), (0, 4));
    }

    #[test]
    fn substitution_insertion_deletion_each_count_one() {
        assert_eq!(word_errors("a b c", "a x c d"), (2, 3));
        assert_eq!(word_errors("a b c", "a c"), (1, 3));
    }

    #[test]
    fn empty_hypothesis_counts_every_reference_word() {
        assert_eq!(word_errors("a b c", ""), (3, 3));
        assert_eq!(word_errors("", "a"), (1, 0));
    }

    #[test]
    fn apostrophes_and_hyphens_stay_inside_words() {
        assert_eq!(normalize_words("Don't re-run it, 'please'!"), vec!["don't", "re-run", "it", "please"]);
    }
}
