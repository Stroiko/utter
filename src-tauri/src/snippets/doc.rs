//! The saved text of a snippet: the rich-text editor's (TipTap's) JSON, limited to the formatting
//! Utter supports, with plain-text and HTML rendering.
//!
//! Unknown node or mark types fail to deserialise, which is how unsupported formatting is refused.
//! Unknown attributes are ignored and a missing `content` is empty.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

/// Longest expansion, in visible characters.
pub const MAX_EXPANSION_LEN: usize = 4000;

const ERR_EMPTY: &str = "Please enter a snippet and its expansion.";
const ERR_TOO_LONG: &str = "This expansion is too long. Please shorten it and try again.";
const ERR_LINK: &str = "Links must start with http://, https:// or mailto:.";

/// The whole document: `{"type":"doc","content":[…]}`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(from = "DocRepr", into = "DocRepr")]
pub struct Doc {
    pub content: Vec<Block>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum DocRepr {
    Doc {
        #[serde(default)]
        content: Vec<Block>,
    },
}

impl From<DocRepr> for Doc {
    fn from(r: DocRepr) -> Doc {
        let DocRepr::Doc { content } = r;
        Doc { content }
    }
}

impl From<Doc> for DocRepr {
    fn from(d: Doc) -> DocRepr {
        DocRepr::Doc { content: d.content }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Block {
    Paragraph {
        #[serde(default)]
        content: Vec<Inline>,
    },
    BulletList {
        #[serde(default)]
        content: Vec<ListItem>,
    },
    OrderedList {
        #[serde(default)]
        content: Vec<ListItem>,
    },
}

/// One list item: `{"type":"listItem","content":[…]}`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(from = "ListItemRepr", into = "ListItemRepr")]
pub struct ListItem {
    pub content: Vec<Block>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ListItemRepr {
    ListItem {
        #[serde(default)]
        content: Vec<Block>,
    },
}

impl From<ListItemRepr> for ListItem {
    fn from(r: ListItemRepr) -> ListItem {
        let ListItemRepr::ListItem { content } = r;
        ListItem { content }
    }
}

impl From<ListItem> for ListItemRepr {
    fn from(i: ListItem) -> ListItemRepr {
        ListItemRepr::ListItem { content: i.content }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Inline {
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        marks: Vec<Mark>,
    },
    HardBreak,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Mark {
    Bold,
    Italic,
    Link { attrs: LinkAttrs },
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct LinkAttrs {
    pub href: String,
}

impl Doc {
    /// Trailing empty paragraphs removed, link URLs normalised. Errors: empty expansion,
    /// over `MAX_EXPANSION_LEN`, disallowed link scheme.
    pub fn clean(mut self) -> Result<Doc> {
        while matches!(self.content.last(), Some(Block::Paragraph { content }) if content.is_empty()) {
            self.content.pop();
        }
        for block in &mut self.content {
            normalise_links(block)?;
        }
        if !has_visible_text(&self.content) {
            bail!(ERR_EMPTY);
        }
        if self.visible_len() > MAX_EXPANSION_LEN {
            bail!(ERR_TOO_LONG);
        }
        Ok(self)
    }

    /// The text as plain lines: list markers as `- ` / `1. `, links as `text (url)` (a `mailto:`
    /// link as `text (address)`).
    pub fn plain(&self) -> String {
        plain_blocks(&self.content, 0).join("\n")
    }

    /// Inline HTML (no `<p>`) when `!is_block()`, block HTML otherwise.
    pub fn html(&self) -> String {
        match self.content.as_slice() {
            [Block::Paragraph { content }] => inline_html(content),
            blocks => blocks_html(blocks),
        }
    }

    /// Any bold, italic, link or list.
    pub fn is_formatted(&self) -> bool {
        self.content.iter().any(|b| match b {
            Block::Paragraph { content } => content.iter().any(|i| match i {
                Inline::Text { marks, .. } => !marks.is_empty(),
                Inline::HardBreak => false,
            }),
            _ => true,
        })
    }

    /// More than one top-level block, or any list.
    pub fn is_block(&self) -> bool {
        match self.content.as_slice() {
            [Block::Paragraph { .. }] | [] => false,
            _ => true,
        }
    }

    /// Characters of the text itself (hard breaks count one; list markers and link URLs do not).
    pub fn visible_len(&self) -> usize {
        blocks_len(&self.content)
    }
}

fn normalise_links(block: &mut Block) -> Result<()> {
    match block {
        Block::Paragraph { content } => {
            for inline in content {
                if let Inline::Text { marks, .. } = inline {
                    for mark in marks {
                        if let Mark::Link { attrs } = mark {
                            attrs.href = normalise_href(&attrs.href)?;
                        }
                    }
                }
            }
        }
        Block::BulletList { content } | Block::OrderedList { content } => {
            for item in content {
                for b in &mut item.content {
                    normalise_links(b)?;
                }
            }
        }
    }
    Ok(())
}

/// Allows http, https and mailto; a bare `example.com` becomes `https://example.com`.
fn normalise_href(href: &str) -> Result<String> {
    let href = href.trim();
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
        return Ok(href.to_string());
    }
    if href.is_empty() || href.starts_with("//") || has_scheme(href) {
        bail!(ERR_LINK);
    }
    Ok(format!("https://{href}"))
}

/// True for `javascript:…`-style prefixes; `host:8080` is a port, not a scheme.
fn has_scheme(href: &str) -> bool {
    let Some((head, rest)) = href.split_once(':') else { return false };
    let scheme_like = head.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && head.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    scheme_like && !rest.starts_with(|c: char| c.is_ascii_digit())
}

fn has_visible_text(blocks: &[Block]) -> bool {
    blocks.iter().any(|b| match b {
        Block::Paragraph { content } => content
            .iter()
            .any(|i| matches!(i, Inline::Text { text, .. } if !text.trim().is_empty())),
        Block::BulletList { content } | Block::OrderedList { content } => {
            content.iter().any(|item| has_visible_text(&item.content))
        }
    })
}

fn blocks_len(blocks: &[Block]) -> usize {
    let mut total = 0;
    for block in blocks {
        match block {
            Block::Paragraph { content } => {
                for inline in content {
                    total += match inline {
                        Inline::Text { text, .. } => text.chars().count(),
                        Inline::HardBreak => 1,
                    };
                }
            }
            Block::BulletList { content } | Block::OrderedList { content } => {
                for item in content {
                    total += blocks_len(&item.content);
                }
            }
        }
    }
    total
}

fn link_of(marks: &[Mark]) -> Option<&str> {
    marks.iter().find_map(|m| match m {
        Mark::Link { attrs } => Some(attrs.href.as_str()),
        _ => None,
    })
}

/// A URL with its scheme and trailing slash dropped, for comparing it with link text.
fn bare(s: &str) -> &str {
    let s = s.trim();
    let s = ["https://", "http://", "mailto:"]
        .iter()
        .find_map(|p| s.strip_prefix(p))
        .unwrap_or(s);
    s.strip_suffix('/').unwrap_or(s)
}

/// A link's URL as plain text shows it: a `mailto:` link as just the address.
fn plain_url(url: &str) -> &str {
    match url.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("mailto:") => &url[7..],
        _ => url,
    }
}

/// One piece of inline content: a hard break, or consecutive text nodes sharing the same link
/// (or no link). TipTap splits a link into several nodes where other marks change inside it.
enum Run<'a> {
    Break,
    Text { href: Option<&'a str>, parts: Vec<(&'a str, &'a [Mark])> },
}

fn runs(inlines: &[Inline]) -> Vec<Run<'_>> {
    let mut out: Vec<Run> = Vec::new();
    for inline in inlines {
        match inline {
            Inline::HardBreak => out.push(Run::Break),
            Inline::Text { text, marks } => {
                let href = link_of(marks);
                match out.last_mut() {
                    Some(Run::Text { href: h, parts }) if href.is_some() && *h == href => {
                        parts.push((text, marks))
                    }
                    _ => out.push(Run::Text { href, parts: vec![(text, marks)] }),
                }
            }
        }
    }
    out
}

fn inline_plain(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for run in runs(inlines) {
        match run {
            Run::Break => out.push('\n'),
            Run::Text { href, parts } => {
                let text: String = parts.iter().map(|(t, _)| *t).collect();
                out.push_str(&text);
                if let Some(url) = href {
                    if bare(&text) != bare(url) {
                        out.push_str(&format!(" ({})", plain_url(url)));
                    }
                }
            }
        }
    }
    out
}

fn plain_blocks(blocks: &[Block], depth: usize) -> Vec<String> {
    let pad = "  ".repeat(depth);
    let mut lines = Vec::new();
    for block in blocks {
        match block {
            Block::Paragraph { content } => {
                let text = inline_plain(content).replace('\n', &format!("\n{pad}"));
                lines.push(format!("{pad}{text}"));
            }
            Block::BulletList { content } | Block::OrderedList { content } => {
                let ordered = matches!(block, Block::OrderedList { .. });
                for (n, item) in content.iter().enumerate() {
                    let marker = if ordered { format!("{}. ", n + 1) } else { "- ".to_string() };
                    let (head, rest) = match item.content.split_first() {
                        Some((Block::Paragraph { content }, rest)) => {
                            let text = inline_plain(content).replace('\n', &format!("\n{pad}  "));
                            (Some(format!("{pad}{marker}{text}")), rest)
                        }
                        _ => (None, item.content.as_slice()),
                    };
                    match head {
                        Some(line) => lines.push(line),
                        None if rest.is_empty() => lines.push(format!("{pad}{marker}")),
                        None => {}
                    }
                    lines.extend(plain_blocks(rest, depth + 1));
                }
            }
        }
    }
    lines
}

pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn inline_html(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for run in runs(inlines) {
        match run {
            Run::Break => out.push_str("<br>"),
            Run::Text { href, parts } => {
                let mut html = String::new();
                for (text, marks) in parts {
                    let mut piece = escape(text);
                    if marks.contains(&Mark::Italic) {
                        piece = format!("<em>{piece}</em>");
                    }
                    if marks.contains(&Mark::Bold) {
                        piece = format!("<strong>{piece}</strong>");
                    }
                    html.push_str(&piece);
                }
                if let Some(url) = href {
                    html = format!("<a href=\"{}\">{html}</a>", escape(url));
                }
                out.push_str(&html);
            }
        }
    }
    out
}

fn blocks_html(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        match block {
            Block::Paragraph { content } if content.is_empty() => out.push_str("<p><br></p>"),
            Block::Paragraph { content } => out.push_str(&format!("<p>{}</p>", inline_html(content))),
            Block::BulletList { content } => out.push_str(&list_html("ul", content)),
            Block::OrderedList { content } => out.push_str(&list_html("ol", content)),
        }
    }
    out
}

fn list_html(tag: &str, items: &[ListItem]) -> String {
    let mut out = format!("<{tag}>");
    for item in items {
        out.push_str("<li>");
        let paragraphs = item.content.iter().filter(|b| matches!(b, Block::Paragraph { .. })).count();
        match item.content.split_first() {
            // A lone leading paragraph goes straight inside the item; nested lists follow it.
            Some((Block::Paragraph { content }, rest)) if paragraphs == 1 => {
                out.push_str(&inline_html(content));
                out.push_str(&blocks_html(rest));
            }
            _ => out.push_str(&blocks_html(&item.content)),
        }
        out.push_str("</li>");
    }
    out.push_str(&format!("</{tag}>"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(json: &str) -> Doc {
        serde_json::from_str(json).expect("valid doc")
    }

    fn para(text: &str) -> String {
        format!(r#"{{"type":"paragraph","content":[{{"type":"text","text":"{text}"}}]}}"#)
    }

    fn wrap(blocks: &str) -> Doc {
        doc(&format!(r#"{{"type":"doc","content":[{blocks}]}}"#))
    }

    const SIGNATURE: &str = r#"{"type":"doc","content":[
  {"type":"paragraph","content":[{"type":"text","text":"Best, "},{"type":"text","text":"Kevin","marks":[{"type":"bold"}]}]},
  {"type":"bulletList","content":[
    {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"Builder"}]}]},
    {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"Utter","marks":[{"type":"link","attrs":{"href":"https://example.com","target":"_blank"}}]}]}]}]}]}"#;

    #[test]
    fn plain_keeps_lines_and_list_markers() {
        assert_eq!(doc(SIGNATURE).plain(), "Best, Kevin\n- Builder\n- Utter (https://example.com)");
    }

    #[test]
    fn html_block_form() {
        assert_eq!(
            doc(SIGNATURE).html(),
            r#"<p>Best, <strong>Kevin</strong></p><ul><li>Builder</li><li><a href="https://example.com">Utter</a></li></ul>"#
        );
    }

    #[test]
    fn single_paragraph_is_inline_and_unformatted() {
        let d = doc(r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"a <b> & c"}]}]}"#);
        assert!(!d.is_block() && !d.is_formatted());
        assert_eq!(d.html(), "a &lt;b&gt; &amp; c");
        assert_eq!(d.plain(), "a <b> & c");
    }

    #[test]
    fn ordered_nested_hard_break_and_italic() {
        let d = doc(
            r#"{"type":"doc","content":[
  {"type":"orderedList","content":[
    {"type":"listItem","content":[
      {"type":"paragraph","content":[{"type":"text","text":"One"}]},
      {"type":"bulletList","content":[{"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"Sub"}]}]}]}]},
    {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"Two"}]}]}]},
  {"type":"paragraph","content":[{"type":"text","text":"a"},{"type":"hardBreak"},{"type":"text","text":"b","marks":[{"type":"italic"}]}]}]}"#,
        );
        assert_eq!(d.plain(), "1. One\n  - Sub\n2. Two\na\nb");
        assert_eq!(
            d.html(),
            "<ol><li>One<ul><li>Sub</li></ul></li><li>Two</li></ol><p>a<br><em>b</em></p>"
        );
    }

    #[test]
    fn empty_paragraph_renders_as_break() {
        let d = wrap(&format!(r#"{}, {{"type":"paragraph"}}, {}"#, para("a"), para("b")));
        assert_eq!(d.html(), "<p>a</p><p><br></p><p>b</p>");
        assert_eq!(d.plain(), "a\n\nb");
    }

    #[test]
    fn link_text_equal_to_url_is_not_repeated() {
        let d = doc(
            r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"example.com","marks":[{"type":"link","attrs":{"href":"https://example.com/"}}]}]}]}"#,
        );
        assert_eq!(d.plain(), "example.com");
        assert_eq!(d.html(), r#"<a href="https://example.com/">example.com</a>"#);
    }

    #[test]
    fn mailto_link_shows_the_address_without_the_scheme() {
        let link = |text: &str| {
            doc(&format!(
                r#"{{"type":"doc","content":[{{"type":"paragraph","content":[{{"type":"text","text":"{text}","marks":[{{"type":"link","attrs":{{"href":"mailto:a@b.co"}}}}]}}]}}]}}"#
            ))
        };
        assert_eq!(link("Email me").plain(), "Email me (a@b.co)");
        assert_eq!(link("Email me").html(), r#"<a href="mailto:a@b.co">Email me</a>"#);
        assert_eq!(link("a@b.co").plain(), "a@b.co");
    }

    #[test]
    fn partly_bold_link_is_one_group() {
        let d = doc(
            r#"{"type":"doc","content":[{"type":"paragraph","content":[
  {"type":"text","text":"Click ","marks":[{"type":"link","attrs":{"href":"https://x.co"}}]},
  {"type":"text","text":"here","marks":[{"type":"link","attrs":{"href":"https://x.co"}},{"type":"bold"}]}]}]}"#,
        );
        assert_eq!(d.plain(), "Click here (https://x.co)");
        assert_eq!(d.html(), r#"<a href="https://x.co">Click <strong>here</strong></a>"#);
    }

    #[test]
    fn partly_bold_link_equal_to_url_is_not_repeated() {
        let d = doc(
            r#"{"type":"doc","content":[{"type":"paragraph","content":[
  {"type":"text","text":"exam","marks":[{"type":"link","attrs":{"href":"https://example.com"}}]},
  {"type":"text","text":"ple.com","marks":[{"type":"link","attrs":{"href":"https://example.com"}},{"type":"bold"}]}]}]}"#,
        );
        assert_eq!(d.plain(), "example.com");
    }

    #[test]
    fn round_trips_tiptap_json() {
        let v = serde_json::to_value(doc(SIGNATURE)).unwrap();
        assert_eq!(v["type"], "doc");
        assert_eq!(v["content"][0]["type"], "paragraph");
        assert_eq!(v["content"][0]["content"][1]["marks"][0]["type"], "bold");
        assert_eq!(v["content"][1]["type"], "bulletList");
        assert_eq!(v["content"][1]["content"][0]["type"], "listItem");
        assert_eq!(v["content"][1]["content"][1]["content"][0]["content"][0]["marks"][0]["attrs"]["href"], "https://example.com");
        let back: Doc = serde_json::from_value(v).unwrap();
        assert_eq!(back, doc(SIGNATURE));
    }

    #[test]
    fn unknown_nodes_and_marks_are_refused() {
        let heading = r#"{"type":"doc","content":[{"type":"heading","content":[{"type":"text","text":"x"}]}]}"#;
        assert!(serde_json::from_str::<Doc>(heading).is_err());
        let strike = r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"x","marks":[{"type":"strike"}]}]}]}"#;
        assert!(serde_json::from_str::<Doc>(strike).is_err());
    }

    fn link_doc(href: &str) -> Doc {
        doc(&format!(
            r#"{{"type":"doc","content":[{{"type":"paragraph","content":[{{"type":"text","text":"x","marks":[{{"type":"link","attrs":{{"href":"{href}"}}}}]}}]}}]}}"#
        ))
    }

    fn first_href(d: &Doc) -> String {
        match &d.content[0] {
            Block::Paragraph { content } => match &content[0] {
                Inline::Text { marks, .. } => link_of(marks).unwrap().to_string(),
                _ => panic!("not text"),
            },
            _ => panic!("not a paragraph"),
        }
    }

    #[test]
    fn clean_normalises_and_refuses() {
        assert_eq!(first_href(&link_doc("example.com").clean().unwrap()), "https://example.com");
        assert_eq!(first_href(&link_doc("mailto:a@b.co").clean().unwrap()), "mailto:a@b.co");
        let err = link_doc("javascript:alert(1)").clean().unwrap_err().to_string();
        assert!(err.contains("Links must start with"), "{err}");

        let empty = "Please enter a snippet and its expansion.";
        assert_eq!(wrap(r#"{"type":"paragraph"}"#).clean().unwrap_err().to_string(), empty);
        assert_eq!(wrap(&para("   ")).clean().unwrap_err().to_string(), empty);

        let trimmed = wrap(&format!(r#"{}, {{"type":"paragraph"}}, {{"type":"paragraph"}}"#, para("a")))
            .clean()
            .unwrap();
        assert_eq!(trimmed.content.len(), 1);

        let too_long = wrap(&para(&"a".repeat(4001))).clean().unwrap_err().to_string();
        assert!(too_long.contains("This expansion is too long"), "{too_long}");
        assert!(wrap(&para(&"a".repeat(4000))).clean().is_ok());
    }

    #[test]
    fn formatted_and_block_flags() {
        let bold = doc(
            r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"x","marks":[{"type":"bold"}]}]}]}"#,
        );
        assert!(bold.is_formatted() && !bold.is_block());
        let two = wrap(&format!("{}, {}", para("a"), para("b")));
        assert!(two.is_block() && !two.is_formatted());
        assert_eq!(two.visible_len(), 2);
    }
}
