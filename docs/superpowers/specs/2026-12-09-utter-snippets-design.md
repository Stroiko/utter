# Snippets — design

**Why:** Kevin wants Utter's Snippets page built, copying Wispr Flow: save a short spoken phrase
("my email") with the text it stands for; say the phrase while dictating and the saved text is
pasted in its place. Kevin asked for Wispr's formatting too: bold, italic, lists and links.
Reference: https://docs.wisprflow.ai/articles/5784437944-create-and-use-snippets

**Today:** Snippets is in the sidebar but opens a placeholder (`src/App.tsx`). A dictation goes
transcribe → paste in `src-tauri/src/pipeline/mod.rs` with no step between. Paste is plain text
via the clipboard (`src-tauri/src/paste/mod.rs`, `arboard`). Dictionary (SQLite table, commands,
page) is the pattern to follow.

## Decided with Kevin (2026-12-09)
- Build it like Wispr's desktop Snippets.
- Expansions support **bold, italic, bulleted lists, numbered lists and links**.
- Work happens on the `t3/snippets-section` worktree branch.

## Goals
- **Snippets page**: a list of snippets (trigger on the left, one-line preview of the expansion,
  pencil and bin on the right), an **Add new** button, and an empty state that explains the
  feature with an example. Follows the chosen theme.
- **Add / edit dialog**: a **Snippet** field (what you say) and an **Expansion** rich-text editor
  with buttons for bold, italic, bulleted list, numbered list and link. Ctrl+B, Ctrl+I, Ctrl+K
  (link: text + URL, with Remove), and Markdown-style typing shortcuts (`- `, `1. `, `**x**`).
  Buttons: **Add snippet** / **Save changes**, **Cancel**. Delete asks "Yes, delete it" first.
- **Limits and checks** (Wispr's): trigger trimmed, 1–60 characters; expansion not empty, up to
  4,000 characters; a trigger that matches an existing one is refused with a clear message.
  Hint text under the Snippet field: pick a distinctive phrase ("my email signature"), not a
  common word ("thanks").
- **Expansion while dictating**: after transcription and before paste, every trigger found in the
  transcript is replaced by its expansion.
  - Works when the trigger is the whole dictation or inside a longer sentence; only the trigger
    is replaced.
  - Capitals don't matter. Punctuation and spacing the speech model adds around or between the
    trigger's words don't matter ("My email." and "my, email" both match `my email`).
  - Whole words only: `my email` does not fire inside "my emails" or "army email". A possessive
    ("my company's") still fires for `my company`.
  - When triggers overlap, the longest wins.
  - Said alone, the output is exactly the saved text (the model's trailing period is dropped).
- **Formatted paste**: when an expansion has formatting, the clipboard gets two versions at once,
  HTML and plain text. Apps that take formatting (Slack, Gmail, Word, Outlook) show it; the rest
  (Notepad, terminals, VS Code) get plain text with line breaks and literal list markers
  (`- `, `1. `) and links as `text (url)` or just the URL when the text is the URL.
- A dictation with no formatted snippet pastes exactly as today (plain text only).

## Non-goals
CSV import, team sharing, sync, date or other variables, underline / strikethrough / code /
highlight, snippet search, creating snippets from history, checking triggers against the
dictionary.

## Anti-goals
- A snippet firing when the trigger wasn't said (partial-word matches).
- The saved text being changed on the way out (re-cased, re-punctuated, links dropped).
- Normal dictation getting slower or pasting differently because Snippets exists.
- Anything leaving the PC.

## Approaches
**Editor**
- **Chosen: TipTap** (ProseMirror) limited to paragraph, hard break, bold, italic, bullet list,
  ordered list and link. It is what makes the editor look and behave like Wispr's, it drops
  unsupported formatting when you paste from Word or a web page, and it is bundled JS, so
  install stays one click. Kevin left the how to Claude; this is Claude's call.
- Rejected: Markdown typed into a plain box — no new dependency, but you never see the result and
  it isn't what Wispr does.
- Rejected: a hand-built `contenteditable` — no dependency, but browser editing commands are
  deprecated and inconsistent; the time would go into edge cases.

**Where expansion and rendering happen**
- **Chosen: Rust.** The snippet is stored as the editor's document (JSON). Rust finds triggers
  and renders both the plain-text and HTML versions from that document. Matching and rendering
  are then covered by `cargo test`, and only node types Rust knows can ever reach the clipboard.
- Rejected: the page sends ready-made HTML and Rust pastes it — less Rust, but untested and
  whatever the editor emits goes straight to the clipboard.

**Paste**
- Only sensible way: `arboard`'s HTML-with-plain-text-alternative write (Windows `HTML Format`
  plus Unicode text), still excluded from clipboard history and cloud sync like today.

## Claude's calls (Kevin hasn't seen these in detail — check while reading)
1. **History shows what was pasted** (plain version). Copy / re-paste from history is plain text.
2. **Stats count what you said, not what was pasted.** A 4,000-character snippet from two spoken
   words must not inflate total words or words per minute. The transcript before expansion is
   kept alongside (new nullable column, set only when a snippet fired); the word count, Home
   stats and Insights (catchphrase, most-used word, etc.) use it.
3. **No correction watching for a dictation where a snippet fired.** Editing pasted snippet text
   would otherwise look like fixing a mis-heard word and prompt a dictionary suggestion.
4. **History rows where a snippet fired are read-only for fixes:** no "Fix this word" and no
   Retry on those rows (copy, re-paste and delete still work), with a small "snippet" tag.
   Fixing a word rejoins the text with single spaces, which would flatten the expansion, and
   Retry would undo the fix. Insights and stats always read the spoken text for these rows.
5. **Mid-sentence joins:** the saved text goes in as saved. The only adjustment is not doubling
   punctuation (expansion ends with `.` and the transcript has `.` right after → one `.`). No
   lowercasing of the first letter (Wispr does that; it would damage names and addresses).
6. **Block expansions mid-sentence** (lists or several paragraphs): the words before become their
   own paragraph, then the expansion, then the words after as a paragraph.
7. **The 4,000 limit counts visible characters**, not markup (simpler to understand than Wispr's).
8. **A trigger said twice keeps formatting both times** (Wispr falls back to plain; no reason to
   copy a limitation).
9. **Link URLs** are limited to `http`, `https` and `mailto`; a bare `example.com` gets `https://`.
10. **Word and Outlook may show a formatted dictation in their default web-paste font** rather
    than the font at the cursor (the HTML carries no font styling). Accepted for this build;
    check it by hand, and treat a fix as follow-up work if it looks wrong.
    *Not checked yet (2026-12-09): Word isn't installed on Kevin's PC, so the scripted Word
    check (`--word`) has never run.*
11. Duplicate check is on the normalised trigger (case, punctuation and spacing ignored), so
    "My Email" and "my email." can't both exist.

## Constraints
- Offline; data in the existing SQLite file via a new migration (append to `MIGRATIONS`).
- Snippets are read once per dictation, at key release, like the dictionary.
- No visible added delay: matching is string work over a short transcript.
- `Paster` / `Clipboard` stay behind traits with fakes so the pipeline tests keep working.
- Windows only, like the rest of the app.

## Left to the builder
Table and column names; command names; the matcher's exact normalisation (hyphens, apostrophes,
digits vs number words are not converted); the HTML wrapper details for `HTML Format`; preview
text in the list; dialog layout and toolbar icons; wording of errors and the empty state;
whether the page refreshes by returned list (like Dictionary) or an event.

## Verification
- `cargo test`: matcher (alone, mid-sentence, punctuation, whole-word, possessive, longest wins,
  repeated trigger), renderer (plain and HTML for each node type, link rules, escaping of
  dictated text), store (add, edit, delete, duplicate, limits), pipeline with fakes (plain
  snippet → plain paste; formatted → HTML + plain; no snippet → unchanged), stats use spoken words.
- `pnpm build` passes.
- **End-to-end, scripted (agreed with Kevin 2026-12-09):** the built app is driven like a user.
  - A test-only switch: when an environment variable (e.g. `UTTER_TEST_AUDIO`) names a WAV file,
    the recorder returns that file's audio instead of the mic. Off and inert otherwise; never
    exposed in the UI. Used with `UTTER_DATA_DIR` so the test has its own clean database.
    The same switch lets the hotkey listener accept Ctrl/Win presses sent by a script; it
    normally ignores them, so a script could not start a dictation otherwise.
  - The WAVs are made offline with Windows' built-in text-to-speech (trigger alone, trigger
    mid-sentence, a sentence with no trigger).
  - Playwright attaches to the app's WebView2 over its remote-debugging port
    (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=…`) and uses the Snippets
    page: add a formatted snippet (bold, list, link), edit it, delete it, duplicate refused.
  - The dictation hotkey is pressed and released with `SendInput`; the real speech model
    transcribes the WAV; the paste lands in a real target and is read back:
    a plain `<textarea>` (plain text, list markers) and a `contenteditable` box in Edge under
    Playwright (bold / list / link present in the pasted HTML), and Word via COM if installed (also
    records which font the paste arrived in, for call 10).
  - The script lives in `scripts/` and is run by hand or by the agent, not in `cargo test`.
- By Kevin at the end: his own voice on the Shure, in Slack and Gmail.

**Result (2026-12-09, commit 9871509):** the full scripted run passed 19 of 19 checks. A first
attempt stopped at the fourth dictation because the PC was in use (another window took focus and
a real Ctrl+Win was pressed); Utter left that text on the clipboard instead of pasting, as
designed. Not covered: Word (not installed), Slack, Gmail, a real microphone.
