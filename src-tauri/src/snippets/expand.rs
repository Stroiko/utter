//! Turning a transcript plus the saved snippets into the text to paste.

use super::doc::escape;
use super::matcher::{find, trigger_key};
use super::Snippet;

/// What to paste: plain text always, and HTML when a formatted snippet fired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expanded {
    pub plain: String,
    pub html: Option<String>,
}

fn is_sentence_end(c: char) -> bool {
    matches!(c, '.' | '!' | '?')
}

/// Spaces and punctuation that belong to the sentence a block expansion interrupted.
fn is_gap(c: char) -> bool {
    c.is_whitespace() || matches!(c, ',' | '.' | ';' | ':' | '!' | '?')
}

/// Closes the paragraph being built: trimmed, skipped when empty, joined to the output.
fn flush(paras: &mut Vec<(String, String)>, plain: &mut String, html: &mut String) {
    let (p, h) = (plain.trim().to_string(), html.trim().to_string());
    if !p.is_empty() {
        paras.push((p, format!("<p>{h}</p>")));
    }
    plain.clear();
    html.clear();
}

/// Replaces every spoken trigger in `transcript` with its saved text. `None` when no trigger was
/// said. `html` is `Some` only when a snippet that fired is formatted. Expanded text is never
/// scanned again; dictated text is HTML-escaped.
pub fn expand(transcript: &str, snippets: &[Snippet]) -> Option<Expanded> {
    let keys: Vec<String> = snippets.iter().map(|s| trigger_key(&s.trigger)).collect();
    let hits = find(transcript, &keys);
    if hits.is_empty() {
        return None;
    }
    let formatted = hits.iter().any(|h| snippets[h.index].doc.is_formatted());

    // One hit and no other words: exactly the saved text.
    if let [hit] = hits.as_slice() {
        let rest = format!("{} {}", &transcript[..hit.range.start], &transcript[hit.range.end..]);
        if trigger_key(&rest).is_empty() {
            let doc = &snippets[hit.index].doc;
            return Some(Expanded { plain: doc.plain(), html: formatted.then(|| doc.html()) });
        }
    }

    // Finished paragraphs (only once a block expansion has split the text), then the one being built.
    let mut paras: Vec<(String, String)> = Vec::new();
    let (mut plain, mut html) = (String::new(), String::new());
    let mut any_block = false;
    let mut after_block = false;
    let mut cursor = 0;
    for hit in &hits {
        let doc = &snippets[hit.index].doc;
        let mut before = &transcript[cursor..hit.range.start];
        if after_block {
            before = before.trim_start_matches(is_gap);
        }
        plain.push_str(before);
        html.push_str(&escape(before));
        cursor = hit.range.end;
        if doc.is_block() {
            any_block = true;
            flush(&mut paras, &mut plain, &mut html);
            paras.push((doc.plain(), doc.html()));
            after_block = true;
        } else {
            let text = doc.plain();
            plain.push_str(&text);
            html.push_str(&doc.html());
            after_block = false;
            if text.ends_with(is_sentence_end) {
                if let Some(next) = transcript[cursor..].chars().next().filter(|c| is_sentence_end(*c)) {
                    cursor += next.len_utf8();
                }
            }
        }
    }
    let mut after = &transcript[cursor..];
    if after_block {
        after = after.trim_start_matches(is_gap);
    }
    plain.push_str(after);
    html.push_str(&escape(after));

    if !any_block {
        return Some(Expanded { plain, html: formatted.then_some(html) });
    }
    flush(&mut paras, &mut plain, &mut html);
    let plain = paras.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>().join("\n");
    let html = paras.iter().map(|(_, h)| h.as_str()).collect::<String>();
    Some(Expanded { plain, html: formatted.then_some(html) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snippets::{Doc, NewSnippet, Snippet};

    fn d(json: &str) -> Doc {
        serde_json::from_str(json).expect("valid doc")
    }

    fn plain_snip(trigger: &str, text: &str) -> Snippet {
        let json = format!(r#"{{"type":"doc","content":[{{"type":"paragraph","content":[{{"type":"text","text":"{text}"}}]}}]}}"#);
        Snippet { id: 1, trigger: trigger.to_string(), doc: d(&json) }
    }

    fn bold_snip(trigger: &str, text: &str) -> Snippet {
        let json = format!(r#"{{"type":"doc","content":[{{"type":"paragraph","content":[{{"type":"text","text":"{text}","marks":[{{"type":"bold"}}]}}]}}]}}"#);
        Snippet { id: 2, trigger: trigger.to_string(), doc: d(&json) }
    }

    fn sig() -> Snippet {
        let json = r#"{"type":"doc","content":[
  {"type":"paragraph","content":[{"type":"text","text":"Best, "},{"type":"text","text":"Kevin","marks":[{"type":"bold"}]}]},
  {"type":"bulletList","content":[
    {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"Builder"}]}]},
    {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"Utter","marks":[{"type":"link","attrs":{"href":"https://example.com","target":"_blank"}}]}]}]}]}]}"#;
        Snippet { id: 3, trigger: "my email signature".to_string(), doc: d(json) }
    }

    #[test] fn none_when_no_trigger() { assert!(expand("The weather is nice.", &[plain_snip("my email", "k@example.com")]).is_none()); }
    #[test] fn alone_is_exactly_the_saved_text() {
        let e = expand("My email.", &[plain_snip("my email", "k@example.com")]).unwrap();
        assert_eq!((e.plain.as_str(), e.html), ("k@example.com", None));
    }
    #[test] fn inline_mid_sentence() {
        let e = expand("Send it to my email, thanks.", &[plain_snip("my email", "k@example.com")]).unwrap();
        assert_eq!(e.plain, "Send it to k@example.com, thanks.");
    }
    #[test] fn no_doubled_full_stop() {
        assert_eq!(expand("Then say sign off.", &[plain_snip("sign off", "Talk soon.")]).unwrap().plain, "Then say Talk soon.");
    }
    #[test] fn possessive_stays() { assert_eq!(expand("my company's plan", &[plain_snip("my company", "Stroiko Labs")]).unwrap().plain, "Stroiko Labs's plan"); }
    #[test] fn block_mid_sentence_gets_its_own_paragraphs() {
        let e = expand("Please use my email signature, for this one.", &[sig()]).unwrap();
        assert_eq!(e.plain, "Please use\nBest, Kevin\n- Builder\n- Utter (https://example.com)\nfor this one.");
        assert_eq!(e.html.unwrap(), r#"<p>Please use</p><p>Best, <strong>Kevin</strong></p><ul><li>Builder</li><li><a href="https://example.com">Utter</a></li></ul><p>for this one.</p>"#);
    }
    #[test] fn block_alone_is_exactly_the_saved_text() {
        let e = expand("My email signature.", &[sig()]).unwrap();
        assert_eq!(e.plain, "Best, Kevin\n- Builder\n- Utter (https://example.com)");
        assert!(e.html.unwrap().starts_with("<p>Best, "));
    }
    #[test] fn dictated_text_is_escaped_in_html() {
        let e = expand("a < b & bee > \"c\"", &[bold_snip("bee", "B")]).unwrap();
        assert_eq!(e.html.unwrap(), "a &lt; b &amp; <strong>B</strong> &gt; &quot;c&quot;");
        assert_eq!(e.plain, "a < b & B > \"c\"");
    }
    #[test] fn expansion_containing_a_trigger_is_not_expanded_again() {
        let s = [plain_snip("my email", "my email is k@example.com"), plain_snip("k", "nope")];
        assert_eq!(expand("my email", &s).unwrap().plain, "my email is k@example.com");
    }
    #[test] fn repeated_trigger_keeps_formatting() {
        let e = expand("bee and bee", &[bold_snip("bee", "B")]).unwrap();
        assert_eq!(e.html.unwrap(), "<strong>B</strong> and <strong>B</strong>");
    }
    #[test] fn html_only_when_a_formatted_snippet_fired() {
        let s = [plain_snip("my email", "k@example.com"), bold_snip("bee", "B")];
        assert_eq!(expand("my email and more", &s).unwrap().html, None);
    }
    #[test] fn new_snippet_validation() {
        let doc = || plain_snip("x", "text").doc;
        let n = NewSnippet::new("  My Email ", doc()).unwrap();
        assert_eq!((n.trigger.as_str(), n.key.as_str()), ("My Email", "my email"));
        assert_eq!(NewSnippet::new(&"a".repeat(61), doc()).unwrap_err().to_string(), "Snippets are limited to 60 characters.");
        assert!(NewSnippet::new(&"a".repeat(60), doc()).is_ok());
        for t in ["", "  "] {
            assert_eq!(NewSnippet::new(t, doc()).unwrap_err().to_string(), "Please enter a snippet and its expansion.");
        }
        for t in ["?!", "'"] {
            assert_eq!(NewSnippet::new(t, doc()).unwrap_err().to_string(), "A snippet needs at least one letter or number.");
        }
        let empty = d(r#"{"type":"doc","content":[]}"#);
        assert_eq!(NewSnippet::new("ok", empty).unwrap_err().to_string(), "Please enter a snippet and its expansion.");
    }
}
