//! Finding the pasted text again inside a field the user keeps editing. Only short anchors around
//! the span are kept (in memory, for the watch), never the rest of the field.

const ANCHOR_CHARS: usize = 32;

/// Where the pasted text sits: up to 32 characters on each side (empty = start or end of the
/// field), its original byte offset, and its length in characters.
#[derive(Debug, Clone)]
pub struct Anchors {
    before: String,
    after: String,
    offset: usize,
    pasted_len: usize,
}

impl Anchors {
    pub fn before_len(&self) -> usize {
        self.before.chars().count()
    }

    pub fn after_len(&self) -> usize {
        self.after.chars().count()
    }
}

/// Last `n` characters of `s`.
fn tail(s: &str, n: usize) -> &str {
    let start = s.char_indices().rev().nth(n.saturating_sub(1)).map_or(0, |(i, _)| i);
    if n == 0 { &s[s.len()..] } else { &s[start..] }
}

/// First `n` characters of `s`.
fn head(s: &str, n: usize) -> &str {
    let end = s.char_indices().nth(n).map_or(s.len(), |(i, _)| i);
    &s[..end]
}

/// The last place `pasted` appears in `field` where runs of whitespace may differ (an app turned a
/// space into a line break). Returns byte range.
fn find_last_loose(field: &str, pasted: &str) -> Option<(usize, usize)> {
    let words: Vec<&str> = pasted.split_whitespace().collect();
    let first = *words.first()?;
    let mut found = None;
    for (start, _) in field.match_indices(first) {
        let mut pos = start + first.len();
        let mut ok = true;
        for w in &words[1..] {
            let rest = &field[pos..];
            let trimmed = rest.trim_start();
            if trimmed.len() == rest.len() || !trimmed.starts_with(w) {
                ok = false;
                break;
            }
            pos += rest.len() - trimmed.len() + w.len();
        }
        // The last word must end there ("build" is not the start of "builder").
        if ok && !field[pos..].chars().next().is_some_and(char::is_alphanumeric) {
            found = Some((start, pos));
        }
    }
    found
}

/// Finds the text Utter just pasted in `field` (the last occurrence, where a paste usually lands)
/// and records anchors around it. `None` if it isn't there.
pub fn anchor(field: &str, pasted: &str) -> Option<Anchors> {
    let pasted = pasted.trim();
    if pasted.is_empty() {
        return None;
    }
    let (start, end) = match field.rfind(pasted) {
        Some(i) => (i, i + pasted.len()),
        None => find_last_loose(field, pasted)?,
    };
    Some(Anchors {
        before: tail(&field[..start], ANCHOR_CHARS).to_string(),
        after: head(&field[end..], ANCHOR_CHARS).to_string(),
        offset: start,
        pasted_len: pasted.chars().count(),
    })
}

/// The current text between the anchors. `None` when an anchor is gone (the field was cleared or
/// rewritten) or the span grew far past the paste, so nothing outside the span is ever compared.
pub fn locate<'a>(field: &'a str, a: &Anchors) -> Option<&'a str> {
    let start = if a.before.is_empty() {
        0
    } else {
        field
            .match_indices(a.before.as_str())
            .map(|(i, m)| i + m.len())
            .min_by_key(|end| end.abs_diff(a.offset))?
    };
    let end = if a.after.is_empty() { field.len() } else { start + field[start..].find(a.after.as_str())? };
    let span = &field[start..end];
    (span.chars().count() <= a.pasted_len * 3 + 64).then_some(span)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASTED: &str = "On the reducibility build.";

    #[test]
    fn loose_match_needs_a_word_boundary_at_the_end() {
        assert_eq!(find_last_loose("ship the
builder now", "ship the build"), None);
        assert_eq!(find_last_loose("ship the
build now", "ship the build"), Some((0, 14)));
    }

    #[test]
    fn anchor_then_locate_unchanged_returns_pasted() {
        let field = format!("Hi team. {PASTED} Thanks!");
        let a = anchor(&field, PASTED).unwrap();
        assert_eq!(locate(&field, &a), Some(PASTED));
    }

    #[test]
    fn locate_follows_an_edit_inside_the_span() {
        let a = anchor(&format!("Hi. {PASTED} Bye"), PASTED).unwrap();
        assert_eq!(locate("Hi. On the Medusa build. Bye", &a), Some("On the Medusa build."));
    }

    #[test]
    fn locate_survives_text_typed_before_the_span() {
        let a = anchor(&format!("Hi. {PASTED} Bye"), PASTED).unwrap();
        assert_eq!(locate("Hello everyone! Hi. On the Medusa build. Bye", &a), Some("On the Medusa build."));
    }

    #[test]
    fn span_at_start_or_end_of_field() {
        let a = anchor(PASTED, PASTED).unwrap();
        assert_eq!(locate("On the Medusa build.", &a), Some("On the Medusa build."));
        let a = anchor(&format!("Hi. {PASTED}"), PASTED).unwrap();
        assert_eq!(locate("Hi. On the Medusa build.", &a), Some("On the Medusa build."));
    }

    #[test]
    fn span_found_after_whitespace_normalization() {
        let field = "Hi.\r\nOn the\r\nreducibility build. Bye";
        let a = anchor(field, PASTED).unwrap();
        assert_eq!(locate(field, &a), Some("On the\r\nreducibility build."));
    }

    #[test]
    fn locate_returns_none_when_anchors_are_gone() {
        let a = anchor(&format!("Hi. {PASTED} Bye"), PASTED).unwrap();
        assert_eq!(locate("", &a), None);
        assert_eq!(locate("something else entirely", &a), None);
    }

    #[test]
    fn locate_rejects_a_span_that_grew_far_past_the_paste() {
        let a = anchor(&format!("{PASTED} Bye"), PASTED).unwrap();
        let huge = format!("{} Bye", "x ".repeat(200));
        assert_eq!(locate(&huge, &a), None);
    }

    #[test]
    fn anchor_none_when_pasted_text_absent() {
        assert!(anchor("Hi there", PASTED).is_none());
        assert!(anchor("Hi there", "").is_none());
    }

    #[test]
    fn anchor_prefers_the_last_occurrence() {
        let field = format!("{PASTED} and again {PASTED}");
        let a = anchor(&field, PASTED).unwrap();
        let edited = format!("{PASTED} and again On the Medusa build.");
        assert_eq!(locate(&edited, &a), Some("On the Medusa build."));
    }

    #[test]
    fn anchors_are_at_most_32_chars_and_char_safe() {
        let field = format!("{}é {PASTED} {}ü", "a".repeat(50), "b".repeat(50));
        let a = anchor(&field, PASTED).unwrap();
        assert!(a.before_len() <= 32 && a.after_len() <= 32);
        assert_eq!(locate(&field, &a), Some(PASTED));
    }
}
