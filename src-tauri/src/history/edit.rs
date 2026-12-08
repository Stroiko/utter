//! Fixing one misheard word in a dictation.

fn is_edge_punct(c: char) -> bool {
    c.is_ascii_punctuation()
}

/// Replaces the `index`-th whitespace-separated word of `text`, keeping the punctuation around it
/// ("reducibility," → "Medusa,"). Returns the new text (words joined by single spaces) and the word
/// to add to the dictionary (the replacement without surrounding punctuation). `None` when `index`
/// is out of range or the replacement has no letters or digits left.
pub fn replace_word(text: &str, index: usize, replacement: &str) -> Option<(String, String)> {
    let dictionary_word = replacement.trim().trim_matches(is_edge_punct).trim();
    if dictionary_word.is_empty() {
        return None;
    }
    let mut words: Vec<String> = text.split_whitespace().map(String::from).collect();
    let token = words.get(index)?;
    let core = token.trim_matches(is_edge_punct);
    let new_token = if core.is_empty() {
        dictionary_word.to_string()
    } else {
        let start = token.find(core).unwrap_or(0);
        format!("{}{}{}", &token[..start], dictionary_word, &token[start + core.len()..])
    };
    words[index] = new_token;
    Some((words.join(" "), dictionary_word.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
