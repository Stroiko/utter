//! The safety check on the cleanup model's output. The model may add punctuation, quotation marks,
//! capitals and list layout. It may remove words only in two cases: spoken list cues ("item one
//! is", "first") when the output really is a list, and a self-correction ("2, actually 3"), where
//! one short run of words ending in the correction cue goes. Anything else means it reworded the
//! dictation, and Utter pastes the transcript instead.

/// Words a spoken list cue is made of.
const LIST_CUE_WORDS: &[&str] = &[
    "item", "number", "point", "step", "is", "are", "and", "then", "next", "also", "finally", "lastly", "first",
    "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth", "firstly", "secondly",
    "thirdly", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
];
/// Phrases that mark a self-correction, as word sequences.
const CORRECTION_CUES: &[&[&str]] = &[
    &["actually"], &["no"], &["i", "mean"], &["sorry"], &["wait"], &["or", "rather"], &["scratch", "that"],
    &["make", "it"], &["make", "that"],
];
/// The longest self-correction that may be removed, cue included.
const MAX_CORRECTION_DROP: usize = 8;

/// A leading list marker: "1." "1)" "-" "*" "•", followed by a space.
fn strip_marker(line: &str) -> (&str, bool) {
    let t = line.trim_start();
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        let rest = &t[digits..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return (r, true);
        }
    }
    for m in ["- ", "* ", "\u{2022} "] {
        if let Some(r) = t.strip_prefix(m) {
            return (r, true);
        }
    }
    (line, false)
}

/// Lowercase words, ignoring punctuation and list markers ("don't" stays one word).
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let (line, _) = strip_marker(line);
        let mut cur = String::new();
        let chars: Vec<char> = line.chars().map(|c| if c == '\u{2019}' || c == '\u{2018}' { '\'' } else { c }).collect();
        for (i, &c) in chars.iter().enumerate() {
            let inner_apostrophe = c == '\'' && !cur.is_empty() && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric());
            if c.is_alphanumeric() || inner_apostrophe {
                cur.extend(c.to_lowercase());
            } else if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

/// At least two lines start with a list marker.
fn is_list(text: &str) -> bool {
    text.lines().filter(|l| strip_marker(l).1).count() >= 2
}

/// Words removed from `input` to get `output` (earliest matches), or None if `output` isn't `input`
/// with words removed.
fn removed<'a>(input: &'a [String], output: &[String]) -> Option<Vec<&'a str>> {
    let (mut dropped, mut i) = (Vec::new(), 0);
    for w in input {
        if i < output.len() && output[i] == *w {
            i += 1;
        } else {
            dropped.push(w.as_str());
        }
    }
    (i == output.len()).then_some(dropped)
}

/// One run of at most `MAX_CORRECTION_DROP` words, ending in a correction cue, can be cut from
/// `input` to give `output`.
fn is_correction(input: &[String], output: &[String]) -> bool {
    let gone = input.len().saturating_sub(output.len());
    if gone == 0 || gone > MAX_CORRECTION_DROP {
        return false;
    }
    (0..=input.len() - gone).any(|start| {
        let run = &input[start..start + gone];
        let rest_matches = input[..start].iter().chain(&input[start + gone..]).eq(output.iter());
        rest_matches
            // A correction replaces something said before the cue: "2, actually" (not a lone "Actually,").
            && CORRECTION_CUES.iter().any(|cue| run.len() > cue.len() && run[run.len() - cue.len()..].iter().map(String::as_str).eq(cue.iter().copied()))
    })
}

/// May Utter paste `output` in place of `input`?
pub fn check(input: &str, output: &str) -> bool {
    let (wi, wo) = (words(input), words(output));
    if wi == wo {
        return true;
    }
    if is_list(output) {
        if let Some(dropped) = removed(&wi, &wo) {
            if !dropped.is_empty() && dropped.iter().all(|w| LIST_CUE_WORDS.contains(w)) {
                return true;
            }
        }
    }
    is_correction(&wi, &wo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_quotes_and_punctuation() {
        assert!(check("It contains is, is not.", "It contains \"is\", \"is not\"."));
        assert!(check("She said this is great.", "She said, \"This is great.\""));
        assert!(check("I don't know.", "I don\u{2019}t know."));
    }

    #[test]
    fn allows_a_correction() {
        assert!(check("Let's meet at 2, actually 3.", "Let's meet at 3."));
        assert!(check("We land at 6, scratch that, 7.", "We land at 7."));
        assert!(check("Send it to Tom, no, I mean Sarah.", "Send it to Sarah."));
        assert!(check("Call me at noon, or actually make it one.", "Call me at one."));
        assert!(check("The file is in the docs folder, wait, the assets folder.", "The file is in the assets folder."));
    }

    #[test]
    fn allows_spoken_lists() {
        assert!(check("Item one is eggs, item two is milk, item three is bread.", "1. Eggs\n2. Milk\n3. Bread"));
        assert!(check("For the trip we need. First, sunscreen. Second, a first aid kit.", "For the trip we need:\n1. Sunscreen\n2. A first aid kit"));
    }

    #[test]
    fn rejects_lost_words() {
        assert!(!check("Reply with stop to unsubscribe.", "Stop to unsubscribe."));
        assert!(!check("My manager told me take the day off.", "My manager told me to take the day off."));
        assert!(!check("We need eggs and milk.", "We need eggs, milk and bread."));
    }

    #[test]
    fn rejects_cue_word_drops_outside_lists() {
        assert!(!check("We need eggs and milk.", "We need eggs milk."));
    }

    #[test]
    fn rejects_drops_far_from_a_correction() {
        assert!(!check("I have no idea why the build failed today.", "I have no idea."));
        assert!(!check("Actually, the build failed today.", "The build failed today."));
    }

    #[test]
    fn rejects_dropped_articles_in_lists() {
        assert!(!check("Number one, budget review, number two, the launch date.", "1. Budget review\n2. Launch date"));
    }

    #[test]
    fn words_ignore_markers_and_punctuation() {
        assert_eq!(words("1. Don't stop!\n- Go"), ["don't", "stop", "go"]);
        assert_eq!(words("\"quoted\" 'word'"), ["quoted", "word"]);
    }
}
