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
    &["make", "it"], &["make", "that"], &["sorry", "i", "meant"], &["no", "i", "meant"],
];
/// The cues explicit enough to restart a sentence that opens with a pronoun ("I said it, or
/// rather, I implied it"). After a pronoun, bare "no", "wait", "sorry" or "I mean" are too often
/// what the speaker means: "I said no, I stand by it", "I am sorry, I can't come".
const PRONOUN_RESTART_CUES: &[&[&str]] = &[&["sorry", "i", "meant"], &["no", "i", "meant"], &["or", "rather"], &["scratch", "that"]];
/// Sentence openers that make a repeated first word weak evidence of a restart.
const PRONOUNS: &[&str] = &[
    "i", "we", "you", "he", "she", "they", "it", "this", "that", "there", "i'm", "we're", "you're", "he's", "she's",
    "they're", "it's", "i'll", "we'll", "i've", "we've",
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

/// Titles, whose full stop comes before a name and doesn't end a sentence ("Dr. Smith"). Not
/// "St." or "etc.": those can end one, and when in doubt the guard must see a boundary.
const TITLES: &[&str] = &["mr", "mrs", "ms", "dr", "prof"];

/// Does `chars[i]` end a sentence or clause? Every ". ! ? ; : …" and full-width 。！？ does, with
/// or without a space after it, except a "." or ":" between digits ("2.5", "2:30") and the full
/// stop after a title. Erring towards a boundary only ever rejects a correction, never loses text.
/// `prev` is the word right before it, if any.
fn ends_clause(chars: &[char], i: usize, prev: Option<&str>) -> bool {
    match chars[i] {
        '\u{3002}' | '\u{FF01}' | '\u{FF1F}' | '!' | '?' | ';' | '\u{2026}' => true,
        c @ ('.' | ':') => {
            let digit = |j: Option<usize>| j.and_then(|j| chars.get(j)).is_some_and(char::is_ascii_digit);
            let in_number = digit(i.checked_sub(1)) && digit(Some(i + 1));
            let title = c == '.' && prev.is_some_and(|w| TITLES.contains(&w));
            !in_number && !title
        }
        _ => false,
    }
}

/// Lowercase words, each flagged when it starts a sentence, ignoring punctuation and list markers
/// ("don't" stays one word).
fn words_with_starts(text: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let (line, _) = strip_marker(line);
        let mut sentence_start = true; // each line starts afresh
        let mut cur = String::new();
        let mut cur_start = false;
        let chars: Vec<char> = line.chars().map(|c| if c == '\u{2019}' || c == '\u{2018}' { '\'' } else { c }).collect();
        for (i, &c) in chars.iter().enumerate() {
            let inner_apostrophe = c == '\'' && !cur.is_empty() && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric());
            if c.is_alphanumeric() || inner_apostrophe {
                if cur.is_empty() {
                    cur_start = sentence_start;
                    sentence_start = false;
                }
                cur.extend(c.to_lowercase());
            } else {
                let mut prev = None;
                if !cur.is_empty() {
                    let w = std::mem::take(&mut cur);
                    prev = Some(w.clone());
                    out.push((w, cur_start));
                }
                if ends_clause(&chars, i, prev.as_deref()) {
                    sentence_start = true;
                }
            }
        }
        if !cur.is_empty() {
            out.push((cur, cur_start));
        }
    }
    out
}

/// Lowercase words, ignoring punctuation and list markers ("don't" stays one word).
pub fn words(text: &str) -> Vec<String> {
    words_with_starts(text).into_iter().map(|(w, _)| w).collect()
}

/// Indexes (into `words(text)`) of the first word of each list line.
fn list_item_starts(text: &str) -> Vec<usize> {
    let (mut starts, mut n) = (Vec::new(), 0);
    for line in text.lines() {
        let (rest, marker) = strip_marker(line);
        let count = words(rest).len();
        if marker && count > 0 {
            starts.push(n);
        }
        n += count;
    }
    starts
}

/// The output is the input with only spoken list cues removed, each sitting just before a list
/// item ("item two is milk" -> "2. Milk"), never inside one ("buy two cartons").
fn is_spoken_list(input: &[String], output: &[String], output_text: &str) -> bool {
    let starts = list_item_starts(output_text);
    if starts.len() < 2 || input.len() <= output.len() {
        return false;
    }
    // Try every way of pairing the words up ("Third, third party" can drop either "third"), with a
    // table so it stays fast: can[i][j] = input[i..] can become output[j..].
    let (n, m) = (input.len(), output.len());
    let mut can = vec![vec![false; m + 1]; n + 1];
    can[n][m] = true;
    for i in (0..n).rev() {
        for j in (0..=m).rev() {
            let keep = j < m && input[i] == output[j] && can[i + 1][j + 1];
            let drop = LIST_CUE_WORDS.contains(&input[i].as_str()) && starts.contains(&j) && can[i + 1][j];
            can[i][j] = keep || drop;
        }
    }
    can[0][0]
}

/// One run of at most `MAX_CORRECTION_DROP` words, ending in a correction cue, was cut, with the
/// corrected words after it ("meet at 2, actually 3"). A run may start a sentence only when the
/// word after it repeats the run's first word, i.e. the speaker restarted the same phrase ("the
/// cat, sorry, I meant the dog"); so "I'm sorry, I can't come" and "Sorry, I meant to call" stay.
/// The run and the words after it stay in one sentence: "I said no. I will appeal." is two
/// sentences, not a correction.
fn is_correction(input: &[(String, bool)], output: &[String]) -> bool {
    let gone = input.len().saturating_sub(output.len());
    if gone == 0 || gone > MAX_CORRECTION_DROP {
        return false;
    }
    (0..=input.len() - gone).any(|start| {
        let run: Vec<&str> = input[start..start + gone].iter().map(|(w, _)| w.as_str()).collect();
        let words_after = start + gone < input.len();
        let same_slot = words_after && input[start].0 == input[start + gone].0;
        let may_start_here = !input[start].1 || same_slot;
        let one_sentence = input[start + 1..start + gone].iter().all(|(_, s)| !s) && (!words_after || !input[start + gone].1);
        let rest_matches = input[..start].iter().chain(&input[start + gone..]).map(|(w, _)| w).eq(output.iter());
        // A correction replaces something said before the cue: "2, actually" (not a lone "Actually,").
        let ends_in = |cues: &[&[&str]]| cues.iter().any(|cue| run.len() > cue.len() && run[run.len() - cue.len()..].iter().copied().eq(cue.iter().copied()));
        let pronoun_restart = input[start].1 && PRONOUNS.contains(&input[start].0.as_str());
        let cue_ok = if pronoun_restart { ends_in(PRONOUN_RESTART_CUES) } else { ends_in(CORRECTION_CUES) };
        may_start_here && one_sentence && words_after && rest_matches && cue_ok
    })
}

/// May Utter paste `output` in place of `input`?
pub fn check(input: &str, output: &str) -> bool {
    let wi = words_with_starts(input);
    let plain: Vec<String> = wi.iter().map(|(w, _)| w.clone()).collect();
    let wo = words(output);
    if plain == wo {
        return true;
    }
    is_spoken_list(&plain, &wo, output) || is_correction(&wi, &wo)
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
    fn list_words_may_only_go_where_an_item_starts() {
        assert!(!check(
            "Number one, buy two cartons of milk. Number two, call three suppliers.",
            "1. Buy cartons of milk\n2. Call suppliers"
        ));
        assert!(!check("Step one is check the oven is off. Step two is leave.", "1. Check the oven off\n2. Leave"));
        assert!(check("First, sunscreen, then a hat, and finally water.", "1. Sunscreen\n2. A hat\n3. Water"));
        // An item that itself starts with a list word.
        assert!(check(
            "First, missing docs. Second, server downtime. Third, third party delay.",
            "1. Missing docs\n2. Server downtime\n3. Third party delay"
        ));
        assert!(check(
            "Item one is fast breaks, item two is defence, item three is three-point shots.",
            "1. Fast breaks\n2. Defence\n3. Three-point shots"
        ));
    }

    #[test]
    fn ordinary_sorry_wait_no_are_not_corrections() {
        assert!(!check("I'm sorry, I can't come tonight.", "I can't come tonight."));
        assert!(!check("Please wait, the build is running.", "The build is running."));
        assert!(!check("The answer is no. We'll decline.", "We'll decline."));
        assert!(!check("Let's meet at 2, actually.", "Let's meet at."), "nothing after the cue");
    }

    #[test]
    fn allows_a_correction_at_the_start_of_a_sentence() {
        assert!(check("The cat, sorry, I meant the dog sat on the mat.", "The dog sat on the mat."));
        assert!(check("The cat, I mean the dog, sat on the mat.", "The dog sat on the mat."));
        assert!(check("We're done. The red one, no wait, the blue one fits.", "We're done. The blue one fits."));
        assert!(check("Send it to Tom, no, I meant Sarah.", "Send it to Sarah."));
        assert!(check("I said it, or rather, I implied it.", "I implied it."));
    }

    #[test]
    fn a_pronoun_restart_needs_an_explicit_cue() {
        assert!(!check("I said no, I stand by my decision.", "I stand by my decision."));
        assert!(!check("I am sorry, I can't come.", "I can't come."));
        assert!(!check("I know what I mean, I think.", "I think."));
        assert!(!check("I can wait, I have time.", "I have time."));
    }

    #[test]
    fn a_correction_stays_inside_one_sentence() {
        // A whole sentence is not a self-correction, even when the next one opens the same way.
        assert!(!check("I said no. I will appeal.", "I will appeal."));
        assert!(!check("Let's meet at 2. Actually, 3 works.", "Let's meet at 3 works."));
        assert!(!check("I said \"no.\" I will appeal.", "I will appeal."));
        assert!(!check("I said no\u{3002}I will appeal\u{3002}", "I will appeal\u{3002}"));
        assert!(!check("I said no! I will appeal.", "I will appeal."));
    }

    #[test]
    fn a_clause_is_not_a_correction() {
        assert!(!check("I can wait; I have all afternoon.", "I have all afternoon."));
        assert!(!check("I can wait: I have all afternoon.", "I have all afternoon."));
        assert!(!check("I can wait;I have all afternoon.", "I have all afternoon."));
        assert!(!check("I said no!I will appeal.", "I will appeal."));
    }

    #[test]
    fn an_abbreviation_that_ends_a_sentence_still_ends_it() {
        assert!(!check("We moved to Main St. Actually, we still own the old house.", "We still own the old house."));
        assert!(!check("We bought tape, etc. I mean it.", "We bought it."));
    }

    #[test]
    fn decimals_times_and_abbreviations_dont_end_a_sentence() {
        assert!(check("Send it to Dr. Smith, no, I mean Dr. Jones.", "Send it to Dr. Jones."));
        assert!(check("Meet at 2.5, actually 3.", "Meet at 3."));
        assert!(check("Meet at 2:30, actually 3:00.", "Meet at 3:00."));
    }

    #[test]
    fn unicode_cases_match_the_python_guard() {
        assert!(!check("\u{130}stanbul", "I stanbul"));
        assert!(check("Let us meet at 2\u{2028}actually 3.", "Let us meet at 3."));
        assert!(!check("\u{915}\u{93e}", "\u{915}"));
        assert!(!check("I said no.\u{1c}I will appeal.", "I will appeal."));
    }

    #[test]
    fn i_meant_is_a_cue_only_after_sorry_or_no() {
        assert!(!check("I told him what I meant about the budget.", "I told him about the budget."));
        assert!(!check("I told him what I meant to say about the budget.", "I told him about the budget."));
    }

    #[test]
    fn a_sentence_start_correction_needs_the_same_opening_word_after_the_cue() {
        // Ordinary apologies and "I mean" at the start of a sentence stay.
        assert!(!check("I'm sorry, I can't come tonight.", "I can't come tonight."));
        assert!(!check("Sorry, I meant to call you.", "To call you."));
        assert!(!check("Oh no, I mean it this time.", "It this time."));
        assert!(!check("Tom, sorry, Sarah is coming.", "Sarah is coming."), "no matching slot: leave it");
    }

    #[test]
    fn words_ignore_markers_and_punctuation() {
        assert_eq!(words("1. Don't stop!\n- Go"), ["don't", "stop", "go"]);
        assert_eq!(words("\"quoted\" 'word'"), ["quoted", "word"]);
    }
}
