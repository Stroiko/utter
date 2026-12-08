# Utter M2c "Learn from corrections" Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task (Kevin chose inline execution). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** When you retype a word Utter just pasted ("reducibility" → "Medusa"), a small prompt asks "Add 'Medusa' to your dictionary?". It only asks after checking that the word actually fixes what the model heard.

**Architecture:** After each paste, a watcher thread grabs the focused text field through Windows UI Automation (UIA). It finds the span Utter just pasted and keeps only short anchors around it, in memory. For up to 30 s it re-reads the field and extracts the span between the anchors. When the span settles on an edit that replaced 1–3 words, a pure diff produces a candidate (`from` → `to`). The candidate is then verified: the dictation's in-memory audio is re-transcribed with the current dictionary plus `to`, and the prompt shows only if `to` now comes out. Accepting adds the word (source "correction") and updates that dictation's corrected text in history.

**Tech Stack:** As in M2b. The `windows` crate gains `Win32_System_Com`, `Win32_UI_Accessibility` and `Win32_System_Variant`. A second Tauri window (`suggest`) is a Vite multi-page entry.

**Spec:** `docs/superpowers/plans/2026-12-07-utter-m2-your-words.md` (Decisions table, Global Constraints, Review Focus 3, M2c row), `docs/HANDOFF.md` (Dictionary §6).

## Global Constraints

Everything in the M1, M2 and M2b plans' Global Constraints still applies. In addition, verbatim from the M2 plan:
- "The correction watcher reads the focused field only for **≤ 30 s after a paste**, only compares the span Utter pasted, never stores the surrounding text, and can be turned off."
- "Logs never contain transcript text or dictionary words (counts only)."

Decided here:
- **Never read password fields** (`UIA_IsPasswordPropertyId`), fields in another process than the paste target, or fields longer than 50,000 characters.
- The anchors (≤ 32 characters each side) and field text live only in the watcher's memory and are dropped when the watch ends. Nothing about the field is written to disk. The only thing saved is what the user accepts: the dictionary word, plus the dictation's corrected text in Utter's own history.
- A new paste ends the previous watch.
- **Verification uses the dictation's audio from memory**, so it works with audio saving off. The samples are dropped when the watch ends. Clips over 60 s (the Retry limit) are never suggested.
- **The prompt must not take focus** from the app the user is typing in.
- Setting: "Learn from my corrections", **on by default**, in Settings → Privacy. When it's off, no UIA call is made at all.

## Review Focus

1. **Reading more than the pasted span:** apps that rewrite the pasted text (smart quotes, auto-capitalization, a chat app clearing the box on Enter). Expect the watch to give up quietly when the span can't be found, rather than compare a wrong region. Task 3 tests `locate_returns_none_when_anchors_are_gone` and `span_found_after_whitespace_normalization`.
2. **Style edits mistaken for name fixes:** the user changes "big" to "large" or rewrites the sentence. Expect no prompt: more than one changed region means a rewrite, and verification rejects style edits. Tasks 2 and 5 test this.
3. **The prompt stealing focus or showing during typing:** expect a window that never activates, appears ≤ 1 s after the edit settles, and hides after 10 s. Task 1 gates on this, and Task 6 checks it by hand.
4. **Password and secret fields:** expect zero reads. Task 4 tests that `password_field_is_never_read` with a fake field.
5. **Word already in the dictionary, or declined this session:** expect no second prompt. Task 5 tests this.

---

### Task 1: Spike with a decision gate (UIA coverage + non-activating window)

**Files:** Create `src-tauri/examples/uia_probe.rs`. Modify `src-tauri/Cargo.toml` (windows features).

`uia_probe` waits 3 s, then for the focused element prints only:
- process name;
- control type;
- whether it supports TextPattern / ValuePattern;
- IsPassword;
- text length;
- whether the last 20 characters read back.

It never prints the text itself.

- [ ] **Step 1:** Write the probe (COM MTA, `CUIAutomation`, `GetFocusedElement`, `UIA_TextPatternId` → `DocumentRange.GetText(50_000)`, else `UIA_ValuePatternId` → `CurrentValue`).
- [ ] **Step 2:** Run it against: Notepad, Edge (a `<textarea>`), Chrome, Slack, VS Code (editor + chat input), Windows Terminal, Word if installed. Record the matrix in `docs/benchmarks.md` under "Correction watcher coverage".
- [ ] **Step 3:** In a throwaway Tauri build, show a hidden `focusable(false)`, always-on-top, undecorated window while Notepad has focus. Check Notepad keeps the caret and keystrokes.
- [ ] **Step 4:** Ledger the `Ruling:`.
  - **Go** if Notepad, at least one browser and at least one of Slack or VS Code read back, and the window doesn't steal focus.
  - If the window steals focus, fall back to calling `ShowWindow(hwnd, SW_SHOWNOACTIVATE)` on the window's HWND, and re-test.
  - If no browser or chat app reads back, **stop and tell Kevin** before Task 2: the feature would only work in Notepad.
- [ ] **Step 5:** Commit `spike: UI Automation coverage for the correction watcher`.

### Task 2: Pure diff: find the correction

**Files:** Create `src-tauri/src/corrections/mod.rs`, `src-tauri/src/corrections/diff.rs`. Modify `src-tauri/src/lib.rs` (`pub mod corrections;`).

**Interfaces:**
- Produces:
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub struct Correction { pub from: String, pub to: String }`
  - `pub fn find_correction(pasted: &str, edited: &str) -> Option<Correction>`

**Rules:**
- Compare words split on whitespace, with edge punctuation stripped by `history::edit`'s rules. Find the longest common prefix and suffix of words. The middle must be 1–3 words in `pasted` and 1–3 words in `edited`.
- `to` must differ from `from` (case-sensitive; "medusa" → "Medusa" counts), must not be empty, and must be ≤ `MAX_WORD_LEN` characters.
- Return `None` when the edit only adds or deletes words, when the changed middle is longer than 3 words (a rewrite), or when nothing changed.

- [ ] **Step 1: Failing tests:**
  - `single_word_replacement`: ("On the reducibility build.", "On the Medusa build.") → `Some(reducibility → Medusa)`
  - `punctuation_kept_out_of_the_word`: ("ask siobin, then", "ask Siobhan, then") → `Siobhan`
  - `case_fix_counts`: "medusa" → "Medusa"
  - `two_words_into_one`: ("run cube control now", "run kubectl now") → `cube control → kubectl`
  - `no_change_is_none`; `insertion_only_is_none` ("a b" → "a x b"); `deletion_only_is_none`
  - `rewrite_is_none`: 4+ changed words
  - `punctuation_only_change_is_none`: ("Ship it", "Ship it.")
- [ ] **Step 2:** Run, see them fail. **Step 3:** Implement. **Step 4:** Pass.
- [ ] **Step 5:** Commit `feat(corrections): find a word correction in an edited span`.

### Task 3: Pure span tracking: anchors

**Files:** Create `src-tauri/src/corrections/span.rs`.

**Interfaces:**
- Produces:
  - `pub struct Anchors { before: String, after: String, offset: usize, pasted_len: usize }` (`before` and `after` are ≤ 32 chars each; empty means the start or end of the field)
  - `pub fn anchor(field: &str, pasted: &str) -> Option<Anchors>`: finds `pasted` in `field` (exact first, then with runs of whitespace treated as equal), choosing the occurrence closest to the field's end (where a paste usually lands), and records the anchors.
  - `pub fn locate<'a>(field: &'a str, a: &Anchors) -> Option<&'a str>`: finds `before` closest to the original offset, then the first `after` following it, and returns the text between them. Returns `None` if either anchor is missing or the span is longer than `pasted_len * 3 + 64` characters.

- [ ] **Step 1: Failing tests:**
  - `anchor_then_locate_unchanged_returns_pasted`
  - `locate_follows_an_edit_inside_the_span`: "Hi. On the reducibility build. Bye" → after editing → "On the Medusa build."
  - `locate_survives_text_typed_before_the_span` (offset moved)
  - `span_at_start_or_end_of_field` (empty anchors)
  - `span_found_after_whitespace_normalization`: the field has a newline where the paste had a space
  - `locate_returns_none_when_anchors_are_gone`: the field was cleared, as when a chat sends the message
  - `anchor_none_when_pasted_text_absent`
  - `anchors_are_at_most_32_chars`
- [ ] **Step 2:** RED. **Step 3:** Implement (char-boundary safe: index by `char_indices`). **Step 4:** GREEN.
- [ ] **Step 5:** Commit `feat(corrections): track the pasted span with anchors`.

### Task 4: Watch session (pure state machine) + UIA field reader

**Files:** Create `src-tauri/src/corrections/session.rs`, `src-tauri/src/corrections/uia.rs`.

**Interfaces:**
- Produces:
  - `pub const WATCH_FOR: Duration = Duration::from_secs(30)`, `POLL_EVERY: Duration = Duration::from_millis(750)`
  - `pub trait Field { fn is_password(&self) -> bool; fn read(&mut self) -> Option<String>; }`. `uia::UiaField` implements it, and tests use fakes.
  - `pub fn capture_focused(target_pid: u32) -> Option<uia::UiaField>`: `None` if focus is in another process, there is no Text/Value pattern, or the field is a password field.
  - `pub struct Session { … }` with `Session::start(field: &mut dyn Field, pasted: &str) -> Option<Session>` (reads up to 3 times, 300 ms apart, until the pasted text appears; `None` for password fields **without calling `read`**), and `fn observe(&mut self, field_text: Option<&str>, now: Instant) -> Step`.
  - `pub enum Step { Continue, Done(Option<Correction>) }`

**Session rules:**
- Track the latest located span. A candidate is the latest span that differs from the pasted text and is seen unchanged on 2 polls in a row. Return `Done(find_correction(pasted, span))` then.
- When the span is gone (`locate` = `None` or `read` = `None`), return `Done` using the last span seen. A span that was seen only once still counts, because chat apps send on Enter.
- After `WATCH_FOR`, return `Done` with the last span.

- [ ] **Step 1: Failing tests** (fake `Field`, injected `Instant`s):
  - `stable_edit_yields_correction`
  - `edit_then_send_yields_last_seen_correction`: the span edited once, then the field cleared
  - `unchanged_span_until_timeout_yields_none`
  - `typing_in_progress_waits_for_stability`: the span changes on each poll, so `Continue`
  - `password_field_is_never_read`: the fake's `read` panics if called
  - `start_retries_until_paste_appears`
- [ ] **Step 2:** RED. **Step 3:** Implement `session.rs`. Then implement `uia.rs`, which isn't unit tested: COM init per watcher thread, `IUIAutomation::GetFocusedElement`, `CurrentProcessId` check, `IsPassword`, TextPattern → `DocumentRange().GetText(50_000)`, else ValuePattern, and refusal over 50,000 characters. **Step 4:** GREEN.
- [ ] **Step 5:** Commit `feat(corrections): watch session and UI Automation field reader`.

### Task 5: Watcher thread, verification, setting

**Files:** Create `src-tauri/src/corrections/watcher.rs`. Modify:
- `src-tauri/src/engine.rs` (`Work::Retranscribe` gains `extra_vocabulary: Vec<String>`; `Engine::retranscribe_with(samples, extra)`)
- `src-tauri/src/lib.rs`
- `src-tauri/src/store/settings.rs` (`learn_corrections`, default on)

**Interfaces:**
- Consumes: `Session`, `capture_focused`, `Engine`, `Store::words`, `HistoryEntry.id`.
- Produces:
  - `Store::learn_corrections() -> anyhow::Result<bool>` (missing → `true`); `set_learn_corrections(on)`
  - `pub struct WatchRequest { pub dictation_id: i64, pub pasted: String, pub target_pid: u32, pub samples: Arc<Vec<f32>> }`
  - `pub struct Watcher` with `Watcher::spawn(engine: Engine, store: Arc<Store>, on_suggest: Box<dyn Fn(Suggestion) + Send>) -> Watcher` and `fn watch(&self, req: WatchRequest)`. A newer request ends the current watch.
  - `#[derive(Clone, Serialize)] pub struct Suggestion { pub id: u64, pub dictation_id: i64, pub from: String, pub to: String }`
  - `pub fn should_verify(c: &Correction, dictionary: &[String], declined: &HashSet<String>) -> bool`: false if `to` is already in the dictionary (case-insensitive) or was declined this session
  - `pub fn verified(c: &Correction, retranscribed: &str) -> bool`: `to` appears in `retranscribed` as whole word(s), case-sensitive

**Flow on the watcher thread:**
1. Check the setting.
2. Wait 500 ms (after the paste and clipboard restore).
3. `capture_focused(target_pid)`, then `Session::start`, then poll every `POLL_EVERY`.
4. On `Done(Some(c))`: if `should_verify`, call `engine.retranscribe_with(samples, vec![c.to.clone()])`. If `verified`, call `on_suggest`.

Logs:
- `corrections: watching (field found: yes/no)`
- `corrections: candidate (1–3 words) verified/rejected/skipped`

Never words.

In `lib.rs`:
- The `PttUp` handler sends a `WatchRequest` after `record_history`. The target pid comes from the target HWND via `GetWindowThreadProcessId`. Skip the request when `pasted == false` or the clip is over 60 s.
- `Work::Retranscribe` merges the dictionary with `extra_vocabulary`.

- [ ] **Step 1: Failing tests:**
  - `should_verify_skips_known_and_declined_words`
  - `verified_needs_whole_word_case_sensitive_match`: "Medusa" in "the Medusa build" is true; in "the Medusas" it is false; in "the medusa build" it is false
  - `learn_corrections_defaults_on_and_roundtrips`
  - `retranscribe_with_sends_extra_vocabulary` (engine)
- [ ] **Step 2:** RED. **Step 3:** Implement. **Step 4:** GREEN, `cargo test`.
- [ ] **Step 5:** Manual: dictate into Notepad, retype one word, and check the log shows `candidate … verified` (with the suggest window stubbed by a log line).
- [ ] **Step 6:** Commit `feat(corrections): watch pasted text and verify candidate words`.

### Task 6: The suggestion prompt

**Files:**
- Create `suggest.html`, `src/suggest/main.tsx`, `src/suggest/Suggest.tsx`, `src-tauri/src/corrections/suggest.rs`
- Modify `vite.config.ts` (multi-page input), `src-tauri/tauri.conf.json` (second window), `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src/lib/api.ts`, `src/styles.css`, `src-tauri/capabilities/default.json` (allow the `suggest` window)

**Interfaces:**
- Window `suggest`:
  - 360×96 logical px, bottom-right of the primary monitor's work area, 16 px margin;
  - hidden at start; undecorated, always on top, skip taskbar, not focusable (per Task 1's ruling);
  - shown on `on_suggest` and hidden 10 s later, or on accept or dismiss.
- `suggest.rs`: `pub struct Suggestions` (managed state) holding `Mutex<Option<Suggestion>>` plus a declined `HashSet<String>` (lowercased `to`). It provides `offer(&self, app, s)`, `accept(&self, store, id) -> anyhow::Result<()>` and `dismiss(&self, id)`.
- `accept` does three things:
  - calls `store.add_word(&to, WordSource::Correction)`;
  - for the dictation's current text (corrected, else original), replaces the `from` words with `to` (`history::fix_word`-style, through a new `history::apply_correction(store, dictation_id, from, to)`);
  - emits `utter://dictionary-changed`.
- Commands: `suggestion_accept(id: u64)`, `suggestion_dismiss(id: u64)`. Event `utter://suggestion` carries a `Suggestion`.
- Copy: "Add **Medusa** to your dictionary?" with the small line "You changed “reducibility” to “Medusa”." Buttons **Add** (honey) and **Not now**.

- [ ] **Step 1: Failing tests** (Rust):
  - `accept_adds_correction_word_and_updates_history`
  - `apply_correction_replaces_first_matching_words_only`
  - `accept_with_stale_id_is_an_error`
  - `dismiss_remembers_declined_word`
- [ ] **Step 2:** RED. **Step 3:** Implement Rust, then the window and UI. **Step 4:** GREEN, then `pnpm build`.
- [ ] **Step 5:** Manual: the prompt appears bottom-right without taking focus (keep typing in Notepad while it shows). Add puts the word in the Dictionary tagged "Learned from a correction". Not now hides it, and the same word isn't offered again this session.
- [ ] **Step 6:** Commit `feat(ui): suggestion prompt for corrected words`.

### Task 7: Settings toggle + docs

**Files:** Modify `src/pages/Settings.tsx`, `src/lib/api.ts`, `src-tauri/src/commands.rs` (`Settings` gains `learn_corrections`; command `settings_set_learn_corrections(on)`), `src/pages/Dictionary.tsx` (refresh on `utter://dictionary-changed`), `docs/benchmarks.md`, `README.md`.

- Settings → Privacy, second toggle: "Learn from my corrections". Help text: "After Utter pastes, it watches only that text for 30 seconds. If you retype a word, it offers to add it to your dictionary. Nothing is saved unless you click Add."
- README: one paragraph explaining what the watcher reads and how to turn it off.
- `docs/benchmarks.md`: the coverage matrix from Task 1, plus a line on which apps the prompt was seen working in.

- [ ] **Step 1:** Build. `pnpm build` and `cargo test` pass.
- [ ] **Step 2:** Manual: turn it off, retype a word, and check there's no prompt and no `corrections:` log line except "off".
- [ ] **Step 3:** Commit `feat(ui): learn-from-corrections setting`.

---

**M2c done when:**
- `cargo test` (plus `--include-ignored`) and `pnpm build` pass.
- The 🎥 demo works on a demo profile:
  1. Dictate into Slack or a browser.
  2. Retype one misheard name.
  3. "Add 'X'?" appears without stealing focus.
  4. Add, then dictate again: the name comes out right.
- A fresh reviewer has checked the branch against Global Constraints and Review Focus.
