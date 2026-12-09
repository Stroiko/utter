//! Filler-word removal ("um", "uh"), run on the transcript before anything else.
//!
//! Only sounds that never carry meaning go: um, uh, er, erm, hmm (and their longer spellings).
//! "uh-huh" and "mm-hmm" mean yes and stay; so do "ER" in capitals (emergency room), "mm"
//! (millimetres), and words like "like" or "you know", which often do carry meaning.

/// um, umm, uhm, uh, uhh, er, erm, hm, hmm, ... Not "ER" or "UM" in capitals (an abbreviation),
/// not "Er" unless it opens a sentence with a comma after it (otherwise it's erbium), and not a
/// filler in quotes, which is being talked about as a word.
fn is_filler(tok: &Token, sentence_start: bool) -> bool {
    let word = tok.core.as_str();
    let quoted = |s: &str| s.contains(['"', '\u{201c}', '\u{201d}', '\'', '\u{2018}', '\u{2019}']);
    if quoted(&tok.lead) || quoted(&tok.trail) {
        return false;
    }
    if word.chars().count() > 1 && word.chars().all(|c| c.is_ascii_uppercase()) {
        return false;
    }
    let w = word.to_ascii_lowercase();
    let only = |s: &str, c: char| !s.is_empty() && s.chars().all(|x| x == c);
    if let Some(rest) = w.strip_prefix('u') {
        let hs = rest.trim_start_matches('h');
        return (hs.len() < rest.len() && (hs.is_empty() || only(hs, 'm'))) || only(rest, 'm');
    }
    if w == "er" || w == "erm" {
        return word == w || (sentence_start && tok.trail.contains(','));
    }
    is_hum(&w)
}

/// "hm", "hmm", "hmmm": a hum, or "hm" the unit after a number.
fn is_hum(w: &str) -> bool {
    let ms = w.trim_start_matches('h');
    ms.len() < w.len() && !ms.is_empty() && ms.chars().all(|c| c == 'm')
}

/// Two words that together say yes: "uh huh", "mm hmm".
fn affirmative_pair(a: &str, b: &str) -> bool {
    matches!(a, "uh" | "um" | "mm" | "mhm") && (b == "huh" || b == "mhm" || is_hum(b))
}

/// Should the word at `i` stay even though it sounds like a filler? Inside a quoted phrase, in a
/// spoken "uh huh" / "mm hmm", or "hm" after a number (hectometres).
fn kept_in_context(toks: &[Token], i: usize, in_quote: bool) -> bool {
    let core = |j: usize| toks[j].core.to_lowercase();
    let pair_after = i + 1 < toks.len() && toks[i].trail.is_empty() && affirmative_pair(&core(i), &core(i + 1));
    let pair_before = i > 0 && toks[i - 1].trail.is_empty() && affirmative_pair(&core(i - 1), &core(i));
    let unit = i > 0 && is_hum(&core(i)) && toks[i - 1].core.chars().next().is_some_and(|c| c.is_ascii_digit()) && toks[i - 1].trail.is_empty();
    in_quote || pair_after || pair_before || unit
}

/// Follows double quotes across words, for "a phrase in quotes". `in_quote` is the state before
/// `s`; returns the state after it.
fn quote_state(mut in_quote: bool, s: &str) -> bool {
    for c in s.chars() {
        match c {
            '"' => in_quote = !in_quote,
            '\u{201c}' => in_quote = true,
            '\u{201d}' => in_quote = false,
            _ => {}
        }
    }
    in_quote
}

/// A word with the punctuation stuck to it: `"(` + `um` + `),`.
struct Token {
    lead: String,
    core: String,
    trail: String,
}

fn split(word: &str) -> Token {
    let start = word.find(|c: char| c.is_alphanumeric()).unwrap_or(word.len());
    let end = word.rfind(|c: char| c.is_alphanumeric()).map_or(start, |i| i + word[i..].chars().next().map_or(1, char::len_utf8));
    Token { lead: word[..start].into(), core: word[start..end.max(start)].into(), trail: word[end.max(start)..].into() }
}

fn ends_sentence(trail: &str) -> bool {
    trail.contains(['.', '!', '?', '…'])
}

/// Words that end in a full stop without ending the sentence.
const ABBREVIATIONS: &[&str] = &["approx", "etc", "vs", "mr", "mrs", "ms", "dr", "st", "jr", "sr", "e.g", "i.e", "fig", "dept", "est"];

/// Does a new sentence start after `tok`? Not after "approx." or "etc.".
fn sentence_ends_after(tok: &Token) -> bool {
    // "U.S." and "e.g." have full stops inside, so they're abbreviations too.
    let abbreviation = tok.trail == "." && (tok.core.contains('.') || ABBREVIATIONS.contains(&tok.core.to_lowercase().as_str()));
    ends_sentence(&tok.trail) && !abbreviation
}

/// `text` without filler sounds, with the punctuation and capitals around them tidied. Text with
/// no fillers comes back exactly as it was.
pub fn remove(text: &str) -> String {
    let toks: Vec<Token> = text.split_whitespace().map(split).collect();
    let mut out: Vec<Token> = Vec::new();
    let mut capitalize_next = false;
    let mut carried_lead = String::new();
    let mut in_quote = false;
    let mut removed = false;
    for i in 0..toks.len() {
        in_quote = quote_state(in_quote, &toks[i].lead);
        let quoted = in_quote;
        in_quote = quote_state(in_quote, &toks[i].trail);
        let sentence_start = out.last().is_none_or(sentence_ends_after);
        let mut tok = Token { lead: toks[i].lead.clone(), core: toks[i].core.clone(), trail: toks[i].trail.clone() };
        if !is_filler(&tok, sentence_start) || kept_in_context(&toks, i, quoted) {
            tok.lead = std::mem::take(&mut carried_lead) + &tok.lead;
            if std::mem::take(&mut capitalize_next) {
                let mut chars = tok.core.chars();
                if let Some(first) = chars.next() {
                    tok.core = first.to_uppercase().collect::<String>() + chars.as_str();
                }
            }
            out.push(tok);
            continue;
        }
        removed = true;
        // "(um)" goes with its brackets.
        if let (Some(a), Some(b)) = (tok.lead.rfind(['(', '[']), tok.trail.find([')', ']'])) {
            tok.lead.remove(a);
            tok.trail.remove(b);
        }
        carried_lead.push_str(&tok.lead);
        if ends_sentence(&tok.trail) {
            // "know, um." -> "know."; the full stop moves to the word before, unless it has one ("etc.").
            if let Some(prev) = out.last_mut().filter(|p| !sentence_start && !ends_sentence(&p.trail)) {
                let end: String = tok.trail.chars().filter(|c| matches!(c, '.' | '!' | '?' | '…')).collect();
                prev.trail = prev.trail.trim_end_matches([',', ';', ':']).to_string() + &end;
            }
            capitalize_next = false;
        } else {
            if tok.trail.contains(',') && !sentence_start {
                // "the file, uh, before" -> "the file before".
                if let Some(prev) = out.last_mut() {
                    if prev.trail.ends_with(',') {
                        prev.trail.pop();
                    }
                }
            }
            capitalize_next |= sentence_start;
        }
    }
    if !removed {
        return text.to_string();
    }
    let result = out.iter().map(|t| format!("{}{}{}", t.lead, t.core, t.trail)).collect::<Vec<_>>().join(" ");
    // Only fillers and stray punctuation ("Um — uh."): nothing to paste.
    if result.chars().any(char::is_alphanumeric) {
        result
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::remove;

    #[test]
    fn removes_a_filler_that_opens_the_text_and_capitalizes_the_next_word() {
        assert_eq!(remove("Um, so I was thinking we should meet tomorrow."), "So I was thinking we should meet tomorrow.");
        assert_eq!(remove("uh the report is done."), "The report is done.");
    }

    #[test]
    fn removes_a_filler_between_commas() {
        assert_eq!(remove("I think, uh, the report is almost done."), "I think the report is almost done.");
        assert_eq!(remove("Can you, um, send me the file, uh, before lunch?"), "Can you send me the file before lunch?");
    }

    #[test]
    fn removes_a_filler_without_commas() {
        assert_eq!(remove("I think um the report is done."), "I think the report is done.");
    }

    #[test]
    fn keeps_the_sentence_end_when_the_filler_ends_it() {
        assert_eq!(remove("I don't know, um."), "I don't know.");
        assert_eq!(remove("Is it ready, uh? Let me check."), "Is it ready? Let me check.");
    }

    #[test]
    fn handles_a_filler_after_a_full_stop_and_several_in_a_row() {
        assert_eq!(remove("That works. Um, let's go."), "That works. Let's go.");
        assert_eq!(remove("Um, uh, hmm, okay."), "Okay.");
        assert_eq!(remove("Ummm, we're uhh late."), "We're late.");
    }

    #[test]
    fn keeps_words_that_only_look_like_fillers() {
        let keep = [
            "Uh-huh, that works.",
            "Mm-hmm, sounds good.",
            "She went to the ER last night.",
            "Use a 10 mm bolt.",
            "I like the umbrella and the hummus.",
            "Like, you know, it's fine.",
        ];
        for t in keep {
            assert_eq!(remove(t), t);
        }
    }

    #[test]
    fn keeps_fillers_talked_about_as_words() {
        assert_eq!(remove("Say \u{201c}um\u{201d} after the tone."), "Say \u{201c}um\u{201d} after the tone.");
        assert_eq!(remove("Don't write \"uh\" in the email."), "Don't write \"uh\" in the email.");
    }

    #[test]
    fn er_is_a_filler_only_in_lower_case_or_before_a_comma() {
        assert_eq!(remove("The symbol Er stands for erbium."), "The symbol Er stands for erbium.");
        assert_eq!(remove("Er, I'm not sure."), "I'm not sure.");
        assert_eq!(remove("It was er fine."), "It was fine.");
    }

    #[test]
    fn no_capital_after_an_abbreviation() {
        assert_eq!(remove("Use approx. um five grams."), "Use approx. five grams.");
        assert_eq!(remove("Bring pens, paper, etc. uh and tape."), "Bring pens, paper, etc. and tape.");
    }

    #[test]
    fn a_dictation_of_only_fillers_becomes_empty() {
        assert_eq!(remove("Um."), "");
        assert_eq!(remove("Uh, um..."), "");
        assert_eq!(remove("Um \u{2014} uh."), "");
    }

    #[test]
    fn keeps_fillers_inside_a_quoted_phrase() {
        let t = "She wrote \u{201c}the word um twice\u{201d} in her notes.";
        assert_eq!(remove(t), t);
        let t = "He typed \"so uh yeah\" and sent it.";
        assert_eq!(remove(t), t);
        assert_eq!(remove("She said \"hi\" and um left."), "She said \"hi\" and left.");
    }

    #[test]
    fn a_capital_er_mid_sentence_is_erbium() {
        let t = "Separate the samples labeled Er, Yb, and Lu.";
        assert_eq!(remove(t), t);
    }

    #[test]
    fn keeps_spaced_affirmatives_and_units() {
        for t in ["Uh huh, I agree.", "Mm hmm, sounds good.", "The length is 10 hm."] {
            assert_eq!(remove(t), t);
        }
    }

    #[test]
    fn an_abbreviation_keeps_its_case_and_full_stop() {
        assert_eq!(remove("Check U.S. uh markets tomorrow."), "Check U.S. markets tomorrow.");
        assert_eq!(remove("We sell pens, tape, etc. um."), "We sell pens, tape, etc.");
    }

    #[test]
    fn removes_a_bracketed_filler_with_its_brackets() {
        assert_eq!(remove("Okay, (um) let's go."), "Okay, let's go.");
    }

    #[test]
    fn text_without_fillers_is_untouched() {
        let t = "First line.\nSecond  line.";
        assert_eq!(remove(t), t);
    }
}
