# Snippets Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Snippets page where the user saves a spoken trigger and formatted text; saying the trigger while dictating pastes the saved text (formatted where the app accepts it, plain elsewhere).

**Architecture:** A snippet's expansion is stored as the rich-text editor's JSON document. A new Rust module `snippets` finds triggers in the transcript and renders the plain-text and HTML versions; the pipeline calls it between transcription and paste, and the paster writes HTML plus a plain alternative to the clipboard. React (TipTap) only edits and lists snippets.

**Tech Stack:** Rust (Tauri 2, rusqlite, arboard, serde), React 19 + TypeScript, TipTap, playwright-core and PowerShell for the scripted end-to-end check.

**Spec:** `docs/superpowers/specs/2026-12-09-utter-snippets-design.md` — read it first; "Claude's calls" 1–11 are requirements.

## Global Constraints

- Windows only. Offline: nothing leaves the PC.
- Trigger: trimmed, 1–60 characters, must contain a letter or digit. Expansion: not empty, up to 4,000 visible characters.
- Allowed formatting, exactly: paragraph, line break, bold, italic, bulleted list, numbered list, link. Link URLs: `http`, `https`, `mailto` only; a bare `example.com` becomes `https://example.com`.
- The saved text is never altered on the way out except to avoid doubled sentence punctuation.
- A dictation in which no formatted snippet fired pastes exactly as today (plain text only, same clipboard calls).
- `Recorder`, `Transcriber`, `Paster`, `Clipboard`, `KeySender` stay traits with fakes; existing tests keep passing.
- Database changes are new entries appended to `MIGRATIONS` in `src-tauri/src/store/mod.rs`; never edit an existing entry.
- UI follows the theme tokens in `src/styles.css`; reuse `.dialog`, `.btn-honey`, `.btn-quiet`, `.btn-danger`, `.form-error`.
- Commands run from the repo root: `cargo test --manifest-path src-tauri/Cargo.toml` and `pnpm build`. Both must pass at the end of every task.
- Commit after each task; messages in the repo's style (`feat(snippets): …`), ending with
  `Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>`.

## Review Focus

1. A stored snippet whose document no longer parses (hand-edited DB, older build): dictation and the Snippets list keep working; that snippet is skipped and logged. → Task 4.
2. Non-Latin and emoji text in triggers, transcripts and expansions: no panic on character boundaries, matching still case-insensitive. → Task 2.
3. An expansion that itself contains a trigger (its own or another's): expanded once, never re-scanned. → Task 3.
4. Dictated words containing `<`, `>`, `&` or quotes next to a formatted snippet: they arrive as literal characters, not markup. → Task 3.
5. An expansion that is only spaces / empty paragraphs, or a link with a `javascript:` URL: refused on save with a clear message. → Task 1.

## File Structure

| File | Responsibility |
|---|---|
| `src-tauri/src/snippets/mod.rs` (new) | `Snippet`, `NewSnippet` (validation), re-exports |
| `src-tauri/src/snippets/doc.rs` (new) | The expansion document: JSON model, cleaning, plain and HTML rendering |
| `src-tauri/src/snippets/matcher.rs` (new) | Finding triggers in a transcript |
| `src-tauri/src/snippets/expand.rs` (new) | Transcript + snippets → what to paste |
| `src-tauri/src/store/snippets.rs` (new) | `snippets` table |
| `src-tauri/src/paste/mod.rs` | `Payload`; HTML-with-plain clipboard write |
| `src-tauri/src/pipeline/mod.rs` | Expansion step; `spoken` on the result |
| `src-tauri/src/store/history.rs`, `src-tauri/src/history/{record,edit}.rs` | `spoken` column, word counts, read-only snippet rows |
| `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` | Commands and wiring |
| `src-tauri/src/audio/mod.rs`, `src-tauri/src/hotkey/mod.rs` | Test-only audio file and scripted hotkey |
| `src/lib/api.ts`, `src/pages/Snippets.tsx`, `src/components/SnippetDialog.tsx`, `src/components/SnippetEditor.tsx` (new), `src/App.tsx`, `src/components/HistoryRow.tsx`, `src/styles.css` | UI |
| `scripts/e2e/*` (new) | Scripted end-to-end check |

---

### Task 1: Expansion document

**Files:**
- Create: `src-tauri/src/snippets/mod.rs`, `src-tauri/src/snippets/doc.rs`
- Modify: `src-tauri/src/lib.rs` (add `pub mod snippets;`)

**Interfaces — Produces:**

```rust
// snippets/doc.rs — mirrors TipTap's JSON. Unknown node or mark types fail to deserialize
// (that is how unsupported formatting is refused); unknown attrs are ignored; a missing
// `content` is empty. Serialising writes `"type"` tags back so TipTap can load it.
pub struct Doc { pub content: Vec<Block> }                    // {"type":"doc","content":[…]}
pub enum Block { Paragraph { content: Vec<Inline> }, BulletList { content: Vec<ListItem> }, OrderedList { content: Vec<ListItem> } }
pub struct ListItem { pub content: Vec<Block> }               // {"type":"listItem",…}
pub enum Inline { Text { text: String, marks: Vec<Mark> }, HardBreak }
pub enum Mark { Bold, Italic, Link { attrs: LinkAttrs } }
pub struct LinkAttrs { pub href: String }

impl Doc {
    /// Trailing empty paragraphs removed, link URLs normalised. Errors: empty expansion,
    /// over MAX_EXPANSION_LEN, disallowed link scheme.
    pub fn clean(self) -> anyhow::Result<Doc>;
    pub fn plain(&self) -> String;
    /// Inline HTML (no <p>) when `!is_block()`, block HTML otherwise.
    pub fn html(&self) -> String;
    /// Any bold, italic, link or list.
    pub fn is_formatted(&self) -> bool;
    /// More than one top-level block, or any list.
    pub fn is_block(&self) -> bool;
    /// Characters in `plain()` of the text itself (list markers and link URLs not counted).
    pub fn visible_len(&self) -> usize;
}
pub const MAX_EXPANSION_LEN: usize = 4000;
```

Rendering rules (the tests pin them):
- Plain: blocks joined by `\n`; hard break is `\n`; bullets `- item`; numbers `1. item`; a nested list is indented two spaces per level; a link is its text, plus ` (url)` when the text differs from the URL (ignoring `https://`, `http://`, `mailto:` and a trailing `/`).
- HTML: `<p>`, `<br>`, `<strong>`, `<em>`, `<ul>`, `<ol>`, `<li>`, `<a href="…">`; an empty paragraph is `<p><br></p>`; a list item holding one paragraph renders its content directly inside `<li>`; text and `href` are HTML-escaped (`& < > "`). No `style`, `class` or font attributes.
- Error messages: `Please enter a snippet and its expansion.`, `This expansion is too long. Please shorten it and try again.`, `Links must start with http://, https:// or mailto:.`

- [ ] **Step 1: Write the failing tests** in `doc.rs` (`#[cfg(test)]`), building docs from literal TipTap JSON with a helper `fn doc(json: &str) -> Doc`:

```rust
const SIGNATURE: &str = r#"{"type":"doc","content":[
  {"type":"paragraph","content":[{"type":"text","text":"Best, "},{"type":"text","text":"Kevin","marks":[{"type":"bold"}]}]},
  {"type":"bulletList","content":[
    {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"Builder"}]}]},
    {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"Utter","marks":[{"type":"link","attrs":{"href":"https://example.com","target":"_blank"}}]}]}]}]}]}"#;

#[test] fn plain_keeps_lines_and_list_markers() {
    assert_eq!(doc(SIGNATURE).plain(), "Best, Kevin\n- Builder\n- Utter (https://example.com)");
}
#[test] fn html_block_form() {
    assert_eq!(doc(SIGNATURE).html(),
        r#"<p>Best, <strong>Kevin</strong></p><ul><li>Builder</li><li><a href="https://example.com">Utter</a></li></ul>"#);
}
#[test] fn single_paragraph_is_inline_and_unformatted() {
    let d = doc(r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"a <b> & c"}]}]}"#);
    assert!(!d.is_block() && !d.is_formatted());
    assert_eq!(d.html(), "a &lt;b&gt; &amp; c");
    assert_eq!(d.plain(), "a <b> & c");
}
#[test] fn ordered_nested_hard_break_and_italic() { /* "1. One\n  - Sub\n2. Two" ; <ol>…<ul>… ; <em> ; "a\nb" ↔ "a<br>b" */ }
#[test] fn link_text_equal_to_url_is_not_repeated() { /* text "example.com", href "https://example.com/" → plain "example.com" */ }
#[test] fn round_trips_tiptap_json() { /* serde_json::to_value(doc(SIGNATURE)) has "type":"doc", "bulletList", "listItem", marks "bold" */ }
#[test] fn unknown_nodes_and_marks_are_refused() { /* heading node, strike mark → serde_json::from_str::<Doc> is Err */ }
#[test] fn clean_normalises_and_refuses() {
    // bare "example.com" → "https://example.com"; "mailto:a@b.co" kept
    // "javascript:alert(1)" → Err containing "Links must start with"
    // only empty paragraphs / only spaces → Err "Please enter a snippet and its expansion."
    // trailing empty paragraphs dropped; 4001 visible chars → Err "This expansion is too long"; 4000 ok
}
#[test] fn formatted_and_block_flags() { /* bold only: formatted, not block; two plain paragraphs: block, not formatted */ }
```

Write the commented tests out fully with those values.

- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml snippets::doc` — expected: fails to compile (types missing).
- [ ] **Step 3: Implement** the types and methods above. Serde: internally tagged enums with `#[serde(tag = "type", rename_all = "camelCase")]`, `#[serde(default)]` on `content` / `marks`; `Doc` and `ListItem` carry their own `type` tag on serialise.
- [ ] **Step 4: Run** the same command — expected: all pass.
- [ ] **Step 5: Commit** `feat(snippets): expansion document with plain and HTML rendering`.

---

### Task 2: Trigger matching

**Files:**
- Create: `src-tauri/src/snippets/matcher.rs`
- Modify: `src-tauri/src/snippets/mod.rs`

**Interfaces — Produces:**

```rust
/// Lower-cased words joined by one space. A word is a run of letters, digits, `_`, `'` or `’`;
/// everything else (spaces, punctuation, hyphens) separates words. Empty when there are no words.
pub fn trigger_key(trigger: &str) -> String;

pub struct Hit { pub range: std::ops::Range<usize>, pub index: usize }  // bytes of `transcript`; index into `keys`

/// Non-overlapping hits, left to right. At each word the trigger with the most words wins.
/// The last trigger word also matches with a possessive ending (`'s` / `’s`), which is left
/// outside `range`.
pub fn find(transcript: &str, keys: &[String]) -> Vec<Hit>;
```

- [ ] **Step 1: Write the failing tests** (helper `fn hits(t: &str, triggers: &[&str]) -> Vec<(&str, usize)>` returning matched substring and index):

```rust
#[test] fn alone_ignores_case_and_model_punctuation() { assert_eq!(hits("My email.", &["my email"]), vec![("My email", 0)]); }
#[test] fn punctuation_between_words_is_ignored() { assert_eq!(hits("Send my, email now", &["my email"]), vec![("my, email", 0)]); }
#[test] fn whole_words_only() {
    assert!(hits("my emails are many", &["my email"]).is_empty());
    assert!(hits("army email", &["my email"]).is_empty());
    assert!(hits("it isn't", &["is"]).is_empty());
}
#[test] fn possessive_fires_and_keeps_the_ending() { assert_eq!(hits("my company's plan", &["my company"]), vec![("my company", 0)]); }
#[test] fn longest_trigger_wins() { assert_eq!(hits("use my email signature", &["my email", "my email signature"]), vec![("my email signature", 1)]); }
#[test] fn repeated_and_multiple() { assert_eq!(hits("my email and my email", &["my email"]).len(), 2); }
#[test] fn non_latin_and_emoji_do_not_panic() {
    assert_eq!(hits("Écris à MON ADRESSE 🙂 merci", &["mon adresse"]), vec![("MON ADRESSE", 0)]);
    assert_eq!(hits("送る 私の住所 🙂", &["私の住所"]), vec![("私の住所", 0)]);
}
#[test] fn key_normalises() {
    assert_eq!(trigger_key("  My  E-mail. "), "my e mail");
    assert_eq!(trigger_key("?!"), "");
}
```

- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml snippets::matcher` — expected: compile failure.
- [ ] **Step 3: Implement.** Tokenise the transcript once into `(byte_range, lowercased_word)`; compare word sequences. Use `char_indices` so ranges are always on character boundaries.
- [ ] **Step 4: Run** — expected: pass.
- [ ] **Step 5: Commit** `feat(snippets): trigger matching`.

---

### Task 3: Expansion

**Files:**
- Create: `src-tauri/src/snippets/expand.rs`
- Modify: `src-tauri/src/snippets/mod.rs`

**Interfaces:**
- Consumes: `Doc` (Task 1), `trigger_key`, `find` (Task 2).
- Produces:

```rust
// snippets/mod.rs
pub struct Snippet { pub id: i64, pub trigger: String, pub doc: Doc }
pub const MAX_TRIGGER_LEN: usize = 60;
pub struct NewSnippet { pub trigger: String, pub key: String, pub doc: Doc }
impl NewSnippet {
    /// Trims the trigger, builds its key, cleans the doc. Errors:
    /// "Please enter a snippet and its expansion." (empty trigger or expansion),
    /// "Snippets are limited to 60 characters.", "A snippet needs at least one letter or number."
    pub fn new(trigger: &str, doc: Doc) -> anyhow::Result<NewSnippet>;
}

// snippets/expand.rs
pub struct Expanded { pub plain: String, pub html: Option<String> }
/// `None` when no trigger was said. `html` is `Some` only when a snippet that fired is formatted.
pub fn expand(transcript: &str, snippets: &[Snippet]) -> Option<Expanded>;
```

Join rules:
- The trigger is the whole transcript (no other words): output is exactly the expansion (`doc.plain()` / `doc.html()`); the model's punctuation is dropped.
- Inline expansion (`!is_block()`) mid-sentence: spliced in place. If the expansion's plain text ends with `.`, `!` or `?` and the transcript's next character is `.`, `!` or `?`, drop that one transcript character.
- Block expansion mid-sentence: the text before (trimmed) is its own paragraph, then the expansion, then the text after (trimmed of spaces and leading `, . ; : ! ?`) as its own paragraph; empty sides are omitted. Plain joins with `\n`; HTML wraps the dictated sides in `<p>`.
- Dictated text is HTML-escaped. Expanded text is never scanned again.

- [ ] **Step 1: Write the failing tests** (helpers `plain_snip(trigger, text)` = one paragraph; `sig()` = Task 1's `SIGNATURE` under trigger `my email signature`):

```rust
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
#[test] fn dictated_text_is_escaped_in_html() {
    let bold = /* trigger "bee", one paragraph, text "B" bold */;
    let e = expand("a < b & bee > \"c\"", &[bold]).unwrap();
    assert_eq!(e.html.unwrap(), "a &lt; b &amp; <strong>B</strong> &gt; &quot;c&quot;");
    assert_eq!(e.plain, "a < b & B > \"c\"");
}
#[test] fn expansion_containing_a_trigger_is_not_expanded_again() {
    let s = [plain_snip("my email", "my email is k@example.com"), plain_snip("k", "nope")];
    assert_eq!(expand("my email", &s).unwrap().plain, "my email is k@example.com");
}
#[test] fn repeated_trigger_keeps_formatting() { /* "bee and bee" → html has two <strong>B</strong> */ }
#[test] fn new_snippet_validation() {
    // "  My Email " → trigger "My Email", key "my email"
    // 61 chars → Err "Snippets are limited to 60 characters."; 60 ok
    // "" / "  " → Err "Please enter a snippet and its expansion."
    // "?!" → Err "A snippet needs at least one letter or number."
}
```

- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml snippets` — expected: compile failure.
- [ ] **Step 3: Implement** `Snippet`, `NewSnippet::new`, `expand`.
- [ ] **Step 4: Run** — expected: pass.
- [ ] **Step 5: Commit** `feat(snippets): expand triggers into saved text`.

---

### Task 4: Storage

**Files:**
- Create: `src-tauri/src/store/snippets.rs`
- Modify: `src-tauri/src/store/mod.rs` (new migration, `mod snippets;`)

**Interfaces:**
- Consumes: `Snippet`, `NewSnippet`, `Doc`.
- Produces (on `Store`):

```rust
pub fn snippets(&self) -> anyhow::Result<Vec<Snippet>>;          // ordered by trigger key; rows whose doc doesn't parse are skipped and logged
pub fn add_snippet(&self, s: &NewSnippet) -> anyhow::Result<i64>;
pub fn update_snippet(&self, id: i64, s: &NewSnippet) -> anyhow::Result<()>;
pub fn remove_snippet(&self, id: i64) -> anyhow::Result<()>;
```

Migration (third entry):

```sql
CREATE TABLE snippets (
    id          INTEGER PRIMARY KEY,
    trigger_key TEXT NOT NULL UNIQUE,
    trigger     TEXT NOT NULL,
    doc         TEXT NOT NULL,
    added_at    INTEGER NOT NULL
);
```

Duplicate key on add, or on update when another row has it: error `"{trigger}" already exists in your snippets.` (the new trigger, in straight double quotes).

- [ ] **Step 1: Write the failing tests** in `store/snippets.rs`: `add_then_list` (two snippets, ordered, doc round-trips equal); `duplicate_is_refused_ignoring_case_and_punctuation` (`"my email"` then `"My Email."` → Err containing `already exists in your snippets`, list still 1); `update_changes_trigger_and_doc_and_allows_same_key_on_itself`; `update_to_another_snippets_trigger_is_refused`; `remove_deletes`; `unparseable_doc_row_is_skipped` (insert a row with `doc = 'not json'` via `conn()`, plus one good row → `snippets()` returns only the good one, `Ok`); and in `store/mod.rs` tests, opening a database created at `user_version = 2` gains the table.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml store::snippets` — expected: compile failure.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml` — expected: all pass.
- [ ] **Step 5: Commit** `feat(snippets): store snippets in SQLite`.

---

### Task 5: Formatted paste

**Files:**
- Modify: `src-tauri/src/paste/mod.rs`, `src-tauri/src/pipeline/mod.rs` (call site and `FakePaster` only)

**Interfaces — Produces:**

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payload { pub plain: String, pub html: Option<String> }
impl Payload { pub fn plain(text: impl Into<String>) -> Self; }

pub trait Clipboard {
    fn get_text(&mut self) -> Option<String>;
    fn set_text(&mut self, s: &str) -> anyhow::Result<()>;
    /// Both formats at once: apps that take formatting read `html`, the rest read `plain`.
    fn set_html(&mut self, html: &str, plain: &str) -> anyhow::Result<()>;
}
pub trait Paster: Send { fn paste(&mut self, payload: &Payload, target: &Target) -> anyhow::Result<PasteOutcome>; }
```

`SystemClipboard::set_html` uses `self.0.set().exclude_from_history().exclude_from_cloud().html(html, Some(plain))`. `ClipboardPaster::paste` calls `set_html` when `payload.html` is `Some`, else `set_text(&payload.plain)`; everything else (modifier wait, focus check, combo, restoring the previous text with `set_text`) is unchanged.

- [ ] **Step 1: Write the failing tests** in `paste/mod.rs`: `FakeClipboard::set_html` logs `set_html({html}|{plain})`. Tests: `formatted_payload_sets_html_with_plain_alternative` (log has `set_html(<b>x</b>|x)` and no `set(x)`); `plain_payload_pastes_as_before` (existing happy-path expectations, now via `Payload::plain`); `formatted_payload_restores_previous_text` (after paste the log ends with `set(old)`).
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml paste` — expected: compile failure.
- [ ] **Step 3: Implement**, updating existing paste tests and the pipeline's `FakePaster` / call site to `Payload::plain(text)`.
- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml` — expected: all pass.
- [ ] **Step 5: Commit** `feat(paste): paste formatted text with a plain alternative`.

---

### Task 6: Expansion in the pipeline

**Files:**
- Modify: `src-tauri/src/pipeline/mod.rs`

**Interfaces:**
- Consumes: `snippets::{expand, Snippet}`, `Payload`.
- Produces:

```rust
/// Returns the user's snippets. Called once per dictation, at key release.
pub type SnippetSource = Box<dyn FnMut() -> Vec<Snippet> + Send>;
impl Dictation { pub fn set_snippet_source(&mut self, source: SnippetSource); }

pub struct DictationResult {
    /// What was pasted (the plain version).
    pub text: String,
    /// The transcript before expansion; `Some` only when a snippet fired.
    pub spoken: Option<String>,
    // …existing fields unchanged
}
```

In `finish`, after the empty-transcript check: read the snippets, call `expand`; paste `Payload { plain, html }` when it returns `Some`, else `Payload::plain(text)`. `retranscribe` is unchanged.

- [ ] **Step 1: Write the failing tests** (the `FakePaster` records the `Payload`): `no_snippet_source_pastes_transcript_unchanged` (`spoken == None`); `plain_snippet_expands_before_paste` (transcript `"My email."` → payload `Payload::plain("k@example.com")`, `r.text == "k@example.com"`, `r.spoken == Some("My email.")`); `formatted_snippet_pastes_html_and_plain` (`payload.html.is_some()`); `transcript_without_trigger_is_untouched_even_with_snippets` (`spoken == None`, payload plain equals transcript).
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml pipeline` — expected: compile failure.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml` — expected: all pass.
- [ ] **Step 5: Commit** `feat(pipeline): expand snippets between transcription and paste`.

---

### Task 7: History for snippet dictations

**Files:**
- Modify: `src-tauri/src/store/mod.rs` (migration), `src-tauri/src/store/history.rs`, `src-tauri/src/history/record.rs`, `src-tauri/src/history/edit.rs`, `src-tauri/src/commands.rs` (`history_retry`)

**Interfaces — Produces:**

```rust
pub struct NewDictation<'a> { /* existing */ pub spoken: Option<&'a str> }
pub struct Finished<'a>     { /* existing */ pub spoken: Option<&'a str> }
pub struct HistoryEntry     { /* existing */ pub snippet: bool }   // true when `spoken` is set
pub const SNIPPET_ROW: &str = "This dictation used a snippet, so it can't be edited.";  // history/edit.rs
```

- Migration (fourth entry): `ALTER TABLE dictations ADD COLUMN spoken TEXT;`
- `add_dictation`: `words` counts `spoken` when set, else `text`.
- `insight_rows`: `text` is `COALESCE(spoken, text)`; `corrected` is NULL for rows with `spoken`.
- `fix_word`, `set_corrected_text`, `mark_for_testing` (turning on), `apply_correction` and the `history_retry` command fail with `SNIPPET_ROW` on a snippet row. Delete and un-marking still work.

- [ ] **Step 1: Write the failing tests:** in `store/history.rs` — `snippet_dictation_counts_spoken_words` (text of 40 words, spoken `"My email."` → `words == 2`, `snippet == true`; `stats` total is 2); `insight_rows_use_spoken_text`; `ordinary_dictation_is_not_a_snippet_row`. In `history/edit.rs` — `snippet_rows_refuse_fixes` (each of the four functions returns an error equal to `SNIPPET_ROW`, row unchanged, dictionary unchanged). In `history/record.rs` — `record_passes_spoken_through`.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml history` — expected: compile failure.
- [ ] **Step 3: Implement**; update every existing `NewDictation { … }` / `Finished { … }` literal with `spoken: None`.
- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml` — expected: all pass.
- [ ] **Step 5: Commit** `feat(history): keep what was said when a snippet fired`.

---

### Task 8: Commands and wiring

**Files:**
- Modify: `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: Tasks 3, 4, 6, 7.
- Produces (Tauri commands; each returns the fresh list like `dictionary_add`):

```rust
#[derive(Serialize)] pub struct SnippetView { pub id: i64, pub trigger: String, pub doc: Doc, pub preview: String, pub formatted: bool }
snippets_list(db) -> Result<Vec<SnippetView>, String>
snippets_add(db, trigger: String, doc: Doc) -> Result<Vec<SnippetView>, String>
snippets_update(db, id: i64, trigger: String, doc: Doc) -> Result<Vec<SnippetView>, String>
snippets_remove(db, id: i64) -> Result<Vec<SnippetView>, String>
```

`preview` is `doc.plain()` with line breaks turned into single spaces, cut to 120 characters. A `doc` argument that doesn't deserialize surfaces as `This expansion has formatting Utter doesn't support.` (map the error in the command; take `doc: serde_json::Value` and convert).

In `lib.rs`: register the four commands; `dictation.set_snippet_source` reading `store.snippets()` (on error: log and return an empty list, like `dictionary_words`); `record_history` passes `spoken: r.spoken.as_deref()`; `watch_for_corrections` returns early when `r.spoken.is_some()`.

- [ ] **Step 1: Write the failing test** in `commands.rs` for a pure helper `fn snippet_view(s: Snippet) -> SnippetView`: preview of Task 1's signature is `Best, Kevin - Builder - Utter (https://example.com)`, `formatted == true`; a 300-character paragraph gives a 120-character preview.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml commands` — expected: compile failure.
- [ ] **Step 3: Implement** commands and wiring.
- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml` and `cargo build --manifest-path src-tauri/Cargo.toml` — expected: pass, no warnings added.
- [ ] **Step 5: Commit** `feat(snippets): commands and dictation wiring`.

---

### Task 9: Snippets page

**Files:**
- Create: `src/pages/Snippets.tsx`, `src/components/SnippetDialog.tsx`, `src/components/SnippetEditor.tsx`
- Modify: `src/lib/api.ts`, `src/App.tsx` (route `snippets`, drop it from `PLACEHOLDERS`), `src/styles.css`, `package.json`

**Interfaces:**
- Consumes: the four commands from Task 8.
- Produces in `api.ts`:

```ts
export interface Snippet { id: number; trigger: string; /** TipTap JSON */ doc: unknown; preview: string; formatted: boolean }
export const snippets = {
  list: () => invoke<Snippet[]>("snippets_list"),
  add: (trigger: string, doc: unknown) => invoke<Snippet[]>("snippets_add", { trigger, doc }),
  update: (id: number, trigger: string, doc: unknown) => invoke<Snippet[]>("snippets_update", { id, trigger, doc }),
  remove: (id: number) => invoke<Snippet[]>("snippets_remove", { id }),
};
```

Requirements:
- Dependencies: `@tiptap/react`, `@tiptap/pm`, `@tiptap/starter-kit` (current major; add `@tiptap/extension-link` only if that major's StarterKit lacks Link). Enabled extensions, exactly: document, paragraph, text, hard break, bold, italic, bullet list, ordered list, list item, link (`openOnClick: false`, `autolink: true`), undo/redo. Everything else in StarterKit is switched off, so pasted headings, tables, code, underline and strike are dropped by the editor.
- **Page** (`Snippets.tsx`): title "Snippets", subtitle "Say a short phrase, get saved text.", an **Add new** button, then the list: trigger, one-line `preview`, an edit (pencil) button and a delete (bin) button with `aria-label`s `Edit {trigger}` / `Delete {trigger}`. Delete shows an inline confirm with **Yes, delete it** and **Cancel**. Empty state explains the feature with the example `my email signature`. Loading and error states like `Dictionary.tsx`.
- **Dialog** (`SnippetDialog.tsx`, a `<dialog className="dialog">` like `TestingDialog.tsx`): props `{ snippet: Snippet | null; onClose(): void; onSaved(list: Snippet[]): void }`. Fields: **Snippet** (`<input maxLength={60}>`, hint "Pick a distinctive phrase, like “my email signature”, not a common word like “thanks”."), **Expansion** (`SnippetEditor`). Buttons **Cancel** and **Add snippet** (new) / **Save changes** (edit). Save is disabled while the trigger or the editor is empty. A backend error shows in `.form-error` and the dialog stays open.
- **Editor** (`SnippetEditor.tsx`): props `{ initial: unknown | null; onChange(doc: unknown, isEmpty: boolean): void }`. Toolbar buttons with `aria-label`s `Bold`, `Italic`, `Bulleted list`, `Numbered list`, `Link`, each showing its active state. Ctrl+B / Ctrl+I from TipTap; Ctrl+K and the Link button open a small form (Text, URL, **Apply**, **Remove**) for the selection or the link under the cursor. A character count `n / 4,000` from the editor's text length, shown in the danger colour past the limit.
- Stable hooks for the scripted check: `data-testid` of `snippets-add`, `snippet-trigger`, `snippet-editor` (on the editable element), `snippet-save`, `snippet-row` (each row), `snippet-error`.
- Styles use existing tokens only; the editor's lists, links and bold are readable in all four themes.

- [ ] **Step 1: Add** the dependencies with `pnpm add`, and the `api.ts` types.
- [ ] **Step 2: Build** the editor, dialog and page; route it in `App.tsx`.
- [ ] **Step 3: Run** `pnpm build` — expected: passes with no TypeScript errors.
- [ ] **Step 4: Run** `pnpm tauri dev`, and by hand: add a snippet with bold, a list and a link; it lists with its preview; edit it; adding the same trigger again shows `"…" already exists in your snippets.`; delete it; restart and the remaining snippets are still there. Check Cream and Dark.
- [ ] **Step 5: Commit** `feat(ui): Snippets page with a formatted editor`.

---

### Task 10: History rows for snippet dictations

**Files:**
- Modify: `src/lib/api.ts` (`HistoryEntry.snippet: boolean`), `src/components/HistoryRow.tsx`, `src/styles.css`

Requirements: when `entry.snippet` is true the row shows a small "snippet" tag (same style family as the Dictionary source tag), keeps line breaks in the text (`white-space: pre-wrap`), renders the text as plain text (no per-word "Fix this word" buttons), and hides **Retry** and **Use for testing**. **Copy**, **Unmark** and **Delete** remain. Add `data-testid="history-snippet-tag"` to the tag.

- [ ] **Step 1: Implement.**
- [ ] **Step 2: Run** `pnpm build` — expected: passes.
- [ ] **Step 3: Commit** `feat(ui): mark history rows where a snippet fired`.

---

### Task 11: Test-only audio and scripted hotkey

**Files:**
- Modify: `src-tauri/src/audio/mod.rs`, `src-tauri/src/hotkey/mod.rs`, `src-tauri/src/lib.rs`

**Interfaces — Produces:**

```rust
// audio/mod.rs
/// Test-only stand-in for the microphone: `stop()` returns the 16 kHz mono WAV at `path`
/// (read at stop, so a script can swap the file between dictations). Never opens a device.
pub struct FileRecorder { /* path */ }
impl FileRecorder { pub fn new(path: PathBuf) -> Self; }
impl Recorder for FileRecorder { … }
impl Recorder for Box<dyn Recorder> { … }

// hotkey/mod.rs
/// `accept_injected`: also react to Ctrl/Win events sent by another program (test mode only).
/// Injected events for any other key are always ignored.
pub fn spawn_hook(tx: Sender<HotkeyEvent>, accept_injected: bool) -> anyhow::Result<()>;
```

In `lib.rs::dictation_loop`: `UTTER_TEST_AUDIO` set and non-empty → `log::warn!("TEST MODE: audio comes from {path}; scripted key presses are accepted")`, the recorder is `Box::new(FileRecorder::new(path))`, the indicator gets `LevelMeter::default()`, and `spawn_hook(hotkey_tx, true)`. Otherwise behaviour is byte-for-byte what it is today (`MicRecorder`, `spawn_hook(hotkey_tx, false)`). The variable is read nowhere else and has no UI.

- [ ] **Step 1: Write the failing tests:** `audio` — `file_recorder_returns_the_wav_on_stop` (write one second with `wav::write_16k_mono`, `start()` then `stop()` returns 16,000 samples; a second file written to the same path is returned by the next `stop()`); `file_recorder_missing_file_is_an_error`. `hotkey` — a pure helper `fn should_handle(injected: bool, key: Key, accept_injected: bool) -> bool` with the table: physical any key → true; injected Ctrl/Win with accept → true; injected Ctrl/Win without accept → false; injected `Other` with accept → false.
- [ ] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml` — expected: compile failure.
- [ ] **Step 3: Implement**; `hook_proc` uses `should_handle`.
- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml` — expected: all pass.
- [ ] **Step 5: Commit** `test: audio-from-file and scripted hotkey behind UTTER_TEST_AUDIO`.

---

### Task 12: Scripted end-to-end check

**Files:**
- Create: `scripts/e2e/make-audio.ps1`, `scripts/e2e/hold-hotkey.ps1`, `scripts/e2e/targets.html`, `scripts/e2e/snippets.mjs`, `scripts/e2e/README.md`
- Modify: `package.json` (devDependency `playwright-core`; script `"e2e:snippets": "node scripts/e2e/snippets.mjs"`)

What each file does:
- `make-audio.ps1 -OutDir <dir>`: with `System.Speech.Synthesis.SpeechSynthesizer` and `SpeechAudioFormatInfo(16000, Sixteen, Mono)`, writes `alone.wav` ("My email signature."), `mid.wav` ("Please use my email signature for this one."), `short.wav` ("Send it to my email today.") and `none.wav` ("The weather is nice today.").
- `hold-hotkey.ps1 -Milliseconds 900`: presses Ctrl then Left Win with `SendInput`, waits, releases both.
- `targets.html`: a `<textarea id="plain">` and a `<div id="rich" contenteditable>`.
- `snippets.mjs` (playwright-core), in order:
  1. Requires `src-tauri/target/debug/utter.exe` built with `pnpm tauri build --debug --no-bundle`; exits with a clear message if it is missing or if another `utter.exe` is running.
  2. Makes a temp dir; runs `make-audio.ps1`; starts the exe with `UTTER_DATA_DIR=<temp>/data`, `UTTER_TEST_AUDIO=<temp>/current.wav`, `RUST_LOG=info`, `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333`; waits for `ready in` on its stderr.
  3. `chromium.connectOverCDP("http://127.0.0.1:9333")`, finds the main window's page, opens Snippets and, through the UI (`data-testid`s from Task 9), adds `my email` → `kevin@example.com` and `my email signature` → "Best, **Kevin**", a two-item bulleted list ("Builder", and "Utter" linked to `https://example.com`). Asserts both rows appear, and that adding `My Email.` again shows the already-exists error.
  4. Launches system Edge headed (`chromium.launch({ channel: "msedge", headless: false })`) on `targets.html`.
  5. For each case: copy the WAV to `current.wav`, focus the target element, bring Edge to the front, run `hold-hotkey.ps1`, wait up to 20 s for the target to change, read it back, clear it.
     | WAV | Target | Must hold |
     |---|---|---|
     | `alone` | `#plain` | value is `Best, Kevin\n- Builder\n- Utter (https://example.com)` |
     | `alone` | `#rich` | innerHTML has `<strong>` or `<b>` around `Kevin`, two `<li>`, and an `<a` with `href="https://example.com` |
     | `mid` | `#rich` | text contains `Please use`, `Best, Kevin`, `for this one`; still has the list and link |
     | `short` | `#plain` | value contains `kevin@example.com` and not `Best, Kevin` (shorter trigger; no formatting) |
     | `none` | `#plain` | value contains `weather` and not `Kevin` |
  6. If `New-Object -ComObject Word.Application` works: dictates `alone` into a new document, reads back whether "Kevin" is bold, the list paragraph count, the hyperlink, and **the font name the paste arrived in next to the document's default font**; otherwise prints `Word not installed: skipped`.
  7. In the app window: Home shows five (or six) rows; the snippet ones carry `history-snippet-tag`; the Home total-words figure equals the spoken word counts added up, not the pasted ones.
  8. Prints a pass/fail line per check with what was read back, closes Edge, stops the app, deletes the temp dir. Exit code 1 on any failure.
- `README.md`: how to build and run it, that the installed Utter must be closed first, and that it takes over the keyboard and focus for about a minute.

- [ ] **Step 1: Write** the five files and the `package.json` entries.
- [ ] **Step 2: Build and run:** `pnpm tauri build --debug --no-bundle`, then `pnpm e2e:snippets`. Expected: every line `PASS` (Word may be `skipped`).
- [ ] **Step 3: If a check fails,** work out whether the product or the script is wrong before changing either (superpowers:systematic-debugging). A speech-model mishearing of the synthetic voice is fixed by re-wording the WAV text, never by loosening the matcher. Record the Word font result in the spec under call 10.
- [ ] **Step 4: Run** `cargo test --manifest-path src-tauri/Cargo.toml` and `pnpm build` once more — expected: pass.
- [ ] **Step 5: Commit** `test: scripted end-to-end check for snippets`.

---

## After the last task

Kevin checks with his own voice on the Shure in Slack and Gmail (spec, Verification). Then superpowers:finishing-a-development-branch.
