# Utter M2 "Your words" Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Utter gets names and jargon right for each user: a personal dictionary that biases the speech model while it decodes, a history you can fix words from, and automatic "Add this word?" suggestions when you correct a dictation by hand.

**Architecture:** Each user's dictionary lives in a local SQLite file. Every dictation passes the current word list into the Parakeet decoder as phrase boosting. This is greedy decoding where tokens that continue a dictionary word get a score bonus, so the model weights never change. History rows go to the same SQLite file. After each paste, a corrections watcher reads only the text Utter just pasted through Windows UI Automation, for a short window. If the user retypes a word there, it offers to add the new spelling.

**Tech Stack:** As in M1, plus `rusqlite` (bundled), and either `transcribe-cpp` 0.6 or a vendored phrase-boosting decode loop (decided in Task 1), plus `windows` UI Automation (M2c).

**Spec:** `docs/HANDOFF.md` (Dictionary §6, Home §5), `docs/research/word-boosting.md`, Kevin's decisions below.

## Decisions (Kevin, 2026-12-07)

| Question | Answer |
|---|---|
| Fix names like "Medusa" → "reducibility"? | Yes: a **per-user dictionary**, empty by default, kept only on that user's PC |
| How does the list grow without effort? | **Learn from corrections** and **add from history**, both approved |
| How do corrections get noticed? | **Watch the edit:** after a paste, read that text field through UI Automation, locally, for a short window only |
| Train the model on the user's voice? | No. Biasing only: same model file, instant, reversible |
| Save audio of each dictation? | Yes, as an **opt-in setting, off by default** for users (Kevin turns it on for himself). Local only, **auto-deleted after 7 days** |
| What is saved audio for? | (1) **Retry** a past dictation with the current dictionary; (2) **verify before suggesting**: re-run the clip with the candidate word and suggest it only if that fixes it; (3) a **real-voice test set** |
| Test set from Kevin's recordings? | **Only clips Kevin marks** "Use for testing" in History. Local benchmark runs only; never committed, logged or shown on camera |

## Global Constraints

Everything in the M1 plan's Global Constraints still applies. In addition:
- Dictionary words and history stay in `%LOCALAPPDATA%\Utter\utter.db` and never leave the PC.
- The correction watcher reads the focused field only for **≤ 30 s after a paste**, only compares the span Utter pasted, never stores the surrounding text, and can be turned off.
- Boosting must not raise ASR latency by more than 10% on the fixture (M1 CPU baseline: 214 ms median for 5.47 s of audio).
- Logs never contain transcript text or dictionary words (counts only).

## Review Focus

1. **Over-boosting:** a dictionary word replaces a real word the user meant ("Medusa" showing up when they said "medical"). Expect common speech to stay unchanged. Task 2 pins this with a fixture that contains no dictionary words.
2. **Model tokenization mismatch:** a word whose tokens the model never emits can never be boosted (research §1, PR #4088). Expect every added word to be tokenized with the model's own vocabulary. Task 2 tests a mixed-case word and a word with a digit.
3. **Watcher reading too much:** expect only the pasted span to be compared, and no text persisted except the corrected word pair the user accepts. M2c tests this.
4. **Empty or huge dictionaries:** 0 words must behave exactly like M1, and 500 words must stay within the latency budget. Task 2 benchmarks both.
5. **Duplicate and case variants** ("medusa" vs "Medusa"): expect one entry, keeping the user's last spelling. Task 3 tests this.

---

## Milestones

| # | Milestone | Demo at the end | 🎥 Moment |
|---|---|---|---|
| **M2a** | **Word boosting + Dictionary page** | Say "Medusa" and get "reducibility"; add "Medusa" in the Dictionary page; say it again and get "Medusa" | The fix happening live |
| M2b | **History + Home + add from history + saved audio** | Home lists today's dictations with stats. Click a misheard word, type the right one, and it's added to the dictionary. With audio saving on: Retry re-transcribes a clip with the current dictionary, and "Use for testing" marks clips for the real-voice benchmark (`bench_real` example: re-transcribe marked clips, compare to corrected text, report word accuracy) | The UI reveal; a Retry fixing a word |
| M2c | **Learn from corrections** | Dictate into Slack or a browser, retype one word, and a small prompt asks "Add 'Medusa'?" | "It learned my word" |
| M3 | Mini bar, Esc to cancel, hands-free toggle, **custom hotkey** (so Utter and Wispr Flow can run side by side) | The pill with level bars | — |

The rest of the old map (cleanup, Style, Settings, Installer) follows M3. Only M2a is broken into tasks below. M2b and M2c get their own detailed plans once M2a fixes the decoder interface.

---

## M2a: Word boosting + Dictionary page (detailed)

### Task 1: Runtime spike with a decision gate (transcribe-cpp vs. vendored boost loop)

**Files:**
- Create: `src-tauri/examples/bench_tcpp.rs` (spike only; deleted or promoted in Task 2)
- Create: `src-tauri/tests/fixtures/names-en.wav` (Windows TTS: *"Deploy it with Kubernetes and Tauri, then ask Siobhan to review the Medusa build."*)
- Modify: `scripts/fetch-model.ps1` (only if the gate picks transcribe-cpp: add the Parakeet v2 GGUF, pinned with SHA-256)

**Gate:** switch the runtime to `transcribe-cpp` only if **all** of these hold. Otherwise use the vendored loop (Task 2b).
1. It builds with MSVC, CPU only, statically linked (no extra DLLs to ship).
2. Median CPU latency on `sample-en.wav` is ≤ 1.5× the M1 baseline (≤ 320 ms).
3. With `vocabulary = ["Kubernetes", "Tauri", "Siobhan", "Medusa"]`, at least 3 of the 4 names in `names-en.wav` come out right. Without the vocabulary, record what comes out.
4. `sample-en.wav` still transcribes exactly when that vocabulary is passed.

- [ ] **Step 1:** Check that CMake is available (`cmake --version`, or the one bundled with VS Build Tools). If it's missing, tell Kevin, then run `winget install Kitware.CMake`.
- [ ] **Step 2:** Generate `names-en.wav` (16 kHz mono, System.Speech). Run the current engine on it and record the baseline output in `docs/benchmarks.md`.
- [ ] **Step 3:** Write `bench_tcpp.rs`: load the GGUF, time 10 runs on each fixture with and without the vocabulary, print medians and transcripts.
- [ ] **Step 4:** Run it and score the 4 gate criteria in `docs/benchmarks.md`. Ledger the decision as a `Ruling:`.

### Task 2 (gate = transcribe-cpp): switch the engine and add vocabulary

**Interfaces (produced, used by Tasks 3–5):**
- `pub trait Transcriber: Send { fn transcribe(&mut self, samples_16k_mono: &[f32], vocabulary: &[String]) -> anyhow::Result<String>; }`
- `ParakeetTranscriber::load(model_dir: &Path, device: Device)` keeps its signature, and `default_model_dir()` points at the GGUF directory.

- [ ] **Step 1: Failing tests** in `tests/asr_fixture.rs` (ignored, need the model): `parakeet_transcribes_fixture` (updated for the new signature, empty vocabulary), `vocabulary_fixes_names` (≥ 3/4 names, case-sensitive), and `vocabulary_leaves_plain_speech_alone` (exact `sample-en.wav` transcript with the 4-name vocabulary). Run them and watch them fail on the signature.
- [ ] **Step 2:** Swap the implementation to `transcribe-cpp`. Remove `transcribe-rs`, `vendor/ort-sys`, the `[patch.crates-io]` entry and `vendor/README.md`. Update the fetch script and the README credits (NVIDIA plus the GGUF conversion).
- [ ] **Step 3:** `cargo test -- --include-ignored`. Expected: all pass. Re-run `bench_asr` and update `docs/benchmarks.md`.
- [ ] **Step 4:** Commit: `feat(asr): transcribe-cpp engine with per-dictation vocabulary boosting`.

### Task 2b (gate = vendored loop): phrase boosting in our own decode loop

Same interface and the same three tests as Task 2. The implementation does the following:
- Vendor transcribe-rs's Parakeet `decode_sequence` into `src-tauri/src/asr/decode.rs` (MIT, credited).
- Add `asr/boost.rs`: an Aho-Corasick automaton over token ids. Terms are tokenized with **the model's own vocab**, using greedy longest-match over `vocab.txt` pieces with a leading `▁`. Try each term's capitalized and lowercase forms.
- On each non-blank step, add `BOOST = 3.0` to the logits of tokens that continue an active match. An unfinished match gives its bonus back.

Pure unit tests for the automaton (`boost.rs`):
- `extends_active_match`
- `failure_link_restarts_match`
- `unfinished_match_refunds_bonus`
- `empty_vocabulary_is_noop`

Commit: `feat(asr): phrase boosting in the Parakeet greedy decoder`.

### Task 3: Dictionary store (SQLite)

**Files:** Create `src-tauri/src/store/mod.rs`, `src-tauri/src/store/dictionary.rs`.

**Interfaces:**
- `pub struct Store` with `Store::open(path: &Path) -> anyhow::Result<Store>` and `Store::open_in_memory()` (tests). It runs migrations on open.
- `pub fn default_db_path() -> PathBuf` → `%LOCALAPPDATA%\Utter\utter.db`
- `impl Store { fn add_word(&self, word: &str, source: WordSource) -> anyhow::Result<()>; fn remove_word(&self, word: &str) -> anyhow::Result<()>; fn words(&self) -> anyhow::Result<Vec<DictionaryWord>>; }`
- `pub enum WordSource { Manual, History, Correction }`; `pub struct DictionaryWord { pub word: String, pub source: WordSource, pub added_at: i64 }`

Tests:
- `add_then_list`
- `add_is_case_insensitive_unique_and_keeps_latest_spelling` ("medusa" then "Medusa" → one row, "Medusa")
- `remove_is_case_insensitive`
- `blank_and_overlong_words_are_rejected` (trimmed empty; > 60 chars)
- `migrations_are_idempotent` (open twice)

Commit: `feat(store): local dictionary in SQLite`.

### Task 4: Wire the dictionary into dictation

**Files:** Modify `src-tauri/src/pipeline/mod.rs` and `src-tauri/src/lib.rs`.

- `Dictation::new` takes a vocabulary source: `Box<dyn FnMut() -> Vec<String> + Send>`. It is read once per key release, so a word added a moment ago applies to the next dictation.
- Test: `vocabulary_is_read_at_each_release_and_passed_to_transcriber`. The fake source returns `["Medusa"]`, then `["Medusa", "Tauri"]`, and the fake transcriber logs what it received.
- In `lib.rs`, the source reads `store.words()`. On a store error it falls back to an empty list and logs the count only.

Commit: `feat: dictation uses the personal dictionary`.

### Task 5: Dictionary page (first real UI)

**Files:**
- Create `src/components/Sidebar.tsx`, `src/pages/Dictionary.tsx`, `src/pages/Placeholder.tsx`, `src/lib/api.ts`
- Modify `src/App.tsx`, `src/styles.css`
- Rust: Tauri commands `dictionary_list`, `dictionary_add(word)`, `dictionary_remove(word)` in `src-tauri/src/commands.rs`

Requirements:
- Dark three-column shell from the handoff layout, with our own name, colors and copy. The sidebar has Home, Dictionary, Snippets, Style and Settings. Pages other than Dictionary show "Coming soon".
- The Dictionary page has an input with an Add button (Enter also adds), a list with a remove button on each row, a small "added from correction / history" tag, and an empty state that explains what the dictionary is for.
- The `utter://error` event shows as a banner, which covers the M1 review's silent-startup finding.

Verification:
- `pnpm build` passes.
- Manual check: add "Medusa", restart the app, and the word is still there.

Commit: `feat(ui): app shell and Dictionary page`.

**M2a done when:**
- All tests pass, including the ignored fixture tests with the model present.
- The 🎥 demo works with Kevin's voice: say "Medusa" and get the wrong word, add "Medusa", say it again and get "Medusa".
- The latency budget holds with 0, 4 and 500 words.
