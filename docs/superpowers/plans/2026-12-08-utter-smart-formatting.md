# Smart Formatting Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An optional, off-by-default step that runs each dictation through Utter's fine-tuned cleanup model (via a bundled llama.cpp server) and pastes the result only when a strict safety check passes.

**Architecture:** New `src-tauri/src/formatting/` module: `guard` (pure safety check), `client` (llama-server process + HTTP), `model` (download, checksum, paths), `manager` (state shared by Settings and the dictation thread). The pipeline gains an optional `Formatter` called between transcription and paste. Settings > Formatting drives it through four commands and one event.

**Tech Stack:** Rust (Tauri 2), `ureq` (blocking HTTP, localhost + GitHub download), `sha2`, React.

**Spec:** `docs/superpowers/specs/2026-12-08-utter-smart-formatting-design.md`

## Global Constraints

- Off by default; nothing downloads or starts until the user turns it on and clicks Download.
- Only network use: the model download from the release URL. The server binds `127.0.0.1` only.
- Paste the model output only if `guard::check` passes and it arrived within `FORMAT_TIMEOUT` (1500 ms); otherwise paste the transcript.
- Never format for terminal / IDE-terminal targets (the `SHIFT_INSERT_APPS` list in `paste/combo.rs`).
- Logs carry status and timings only, never text.
- Model v1: `utter-cleanup-q4_k_m.gguf`, 396,704,608 bytes; SHA-256 pinned in code. Release URL is a placeholder constant until the repo exists.
- llama.cpp pinned to b12655 Windows CPU x64; flags `--jinja --chat-template-kwargs {"enable_thinking":false} --temp 0 -c 2048 -np 1`.
- System prompt exactly as trained: `Format this dictation. Add quotation marks, list layout and self-corrections where needed; otherwise return it unchanged.`

## Review Focus

- Server not started yet / crashed mid-session / port taken: dictation must still paste the plain transcript without delay.
- First dictation right after turning the switch on (model still loading): plain transcript, no wait.
- Download interrupted, disk full, or checksum mismatch: no half file used; clear error; Retry works.
- Turning the switch off while a dictation is being formatted: no crash, transcript pasted.
- Very long dictation (several paragraphs): skipped (pasted as transcribed), not truncated.

---

### Task 1: Strict safety check (Rust)

**Files:** Create `src-tauri/src/formatting/mod.rs`, `src-tauri/src/formatting/guard.rs`; modify `src-tauri/src/lib.rs` (`pub mod formatting;`).

**Interfaces — Produces:** `pub fn check(input: &str, output: &str) -> bool`; `pub fn words(text: &str) -> Vec<String>`.

Rules (stricter than `training/guard.py`): compare lowercase words, ignoring punctuation and leading list markers (`1.` `1)` `-` `*` `•`). Equal word sequences pass. Otherwise the output's words must be the input's with words removed, and either (a) the output has at least two list lines and every removed word is a list-cue word (`item number point step is are and then next also finally lastly first second ... tenth firstly secondly thirdly one ... ten`), or (b) the removed words form one contiguous run of at most 8 words that ends at or immediately before a correction cue (`actually`, `no`, `i mean`, `sorry`, `wait`, `or rather`, `scratch that`, `make it`, `make that`), the cue words included.

- [ ] **Step 1: Failing tests** in `guard.rs`:
  - `allows_quotes_and_punctuation`: `check("It contains is, is not.", "It contains \"is\", \"is not\".")`
  - `allows_a_correction`: `check("Let's meet at 2, actually 3.", "Let's meet at 3.")`; `check("We land at 6, scratch that, 7.", "We land at 7.")`
  - `allows_spoken_lists`: `check("Item one is eggs, item two is milk, item three is bread.", "1. Eggs\n2. Milk\n3. Bread")`
  - `rejects_lost_words`: `!check("Reply with stop to unsubscribe.", "Stop to unsubscribe.")`, `!check("My manager told me take the day off.", "My manager told me to take the day off.")`
  - `rejects_cue_word_drops_outside_lists`: `!check("We need eggs and milk.", "We need eggs milk.")`
  - `rejects_drops_far_from_a_correction`: `!check("I have no idea why the build failed today.", "I have no idea.")`
  - `rejects_dropped_articles_in_lists`: `!check("Number one, budget review, number two, the launch date.", "1. Budget review\n2. Launch date")`
- [ ] **Step 2:** `cargo test --lib formatting::guard` → FAIL (module missing).
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test --lib formatting::guard` → PASS.
- [ ] **Step 5:** Port the same two rules to `../utter-model/training/guard.py` (keep its self-tests passing, add the two new rejection cases) and commit there. Re-run `evaluate.py` on round 4 with `--exam`; record the results in the ledger. Expected: exam ≥ 198/204 and held-out "same" ≥ 97% (the stricter check can only reject, so only skill scores may drop).
- [ ] **Step 6:** Commit `feat(formatting): strict safety check for model output`.

### Task 2: Formatter step in the pipeline

**Files:** Modify `src-tauri/src/pipeline/mod.rs`, `src-tauri/src/paste/combo.rs`.

**Interfaces — Produces:**
- `pub trait Formatter: Send { fn format(&mut self, text: &str) -> Option<String>; }` (`None` = not available / failed / too slow).
- `Dictation::set_formatter(&mut self, f: Box<dyn Formatter>)`.
- `paste::combo::is_terminal(process_name: &str) -> bool` (true for `SHIFT_INSERT_APPS`).
- `DictationResult` gains `formatted: FormatOutcome` where `pub enum FormatOutcome { Off, Skipped, Unchanged, Applied, Rejected }` (for logs/insights; never text).

Order in `finish`: transcribe → trim → if formatter set and target app isn't a terminal and text ≤ `MAX_FORMAT_CHARS` (1200): call `format`; use the output when `guard::check(text, &out)` passes → paste. `DictationResult.text` is the text actually pasted (history and the correction watcher use it).

- [ ] **Step 1: Failing tests** (fake formatter returning a fixed string):
  - `formatted_text_is_pasted_when_safe` (`"say yes"` → `"say \"yes\""` pasted, outcome `Applied`)
  - `unsafe_output_falls_back_to_transcript` (formatter drops a word → transcript pasted, `Rejected`)
  - `formatter_none_pastes_transcript` (`Skipped`)
  - `terminals_are_never_formatted` (target `windowsterminal.exe` → formatter not called, `Skipped`)
  - `long_dictations_are_not_formatted` (1201 chars → not called)
  - `no_formatter_is_off` (`Off`)
  - `result_text_is_what_was_pasted` (Applied case: `DictationResult.text` equals the formatted text)
- [ ] **Step 2:** `cargo test --lib pipeline` → FAIL. **Step 3:** implement. **Step 4:** PASS + full `cargo test --lib`.
- [ ] **Step 5:** Commit `feat(formatting): optional formatter step before paste`.

### Task 3: Model file: paths, checksum, download

**Files:** Create `src-tauri/src/formatting/model.rs`; modify `src-tauri/Cargo.toml` (add `ureq` with rustls, `sha2`).

**Interfaces — Produces:**
- `pub const MODEL_FILE: &str = "utter-cleanup-q4_k_m.gguf"`; `pub const MODEL_SHA256: &str` (round-4 file); `pub const MODEL_BYTES: u64 = 396_704_608`; `pub const RELEASE_URL: Option<&str> = None` (placeholder: `https://github.com/<owner>/<repo>/releases/download/cleanup-model-v1/utter-cleanup-q4_k_m.gguf`).
- `pub fn model_path() -> PathBuf` (`UTTER_CLEANUP_MODEL` if set, else `%LOCALAPPDATA%\Utter\models\cleanup\<MODEL_FILE>`).
- `pub fn is_ready() -> bool` (file exists with the expected size; the full hash is checked once after download).
- `pub fn sha256_file(path: &Path) -> anyhow::Result<String>`.
- `pub fn download(url: &str, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool) -> anyhow::Result<()>`: streams to `<file>.part`, verifies size and SHA-256, renames; on any failure deletes the part file.
- `pub fn remove() -> anyhow::Result<()>`.

- [ ] **Step 1: Failing tests:** `sha256_of_known_bytes` (`"abc"` → `ba7816bf…15ad`); `verify_rejects_wrong_hash_and_removes_part` (via a `finish_download(part, expected_hash, expected_len)` helper on a temp file); `env_override_wins` (pure `model_path_from(env, localappdata)`).
- [ ] **Step 2:** FAIL. **Step 3:** implement (compute `MODEL_SHA256` with `sha256_file` on `../utter-model/training/out/utter-cleanup-q4_k_m.gguf`). **Step 4:** PASS.
- [ ] **Step 5:** Commit `feat(formatting): model download with checksum`.

### Task 4: llama-server client

**Files:** Create `src-tauri/src/formatting/client.rs`, `scripts/fetch-llama.ps1`; modify `src-tauri/tauri.conf.json` (`bundle.resources`: `binaries/llama/*`), `.gitignore` (`src-tauri/binaries/llama/`).

**Interfaces — Produces:**
- `pub struct CleanupServer` with `pub fn start(exe: &Path, model: &Path) -> anyhow::Result<Self>` (free 127.0.0.1 port, spawn hidden with the pinned flags, poll `/health` until ready or 30 s), `impl Formatter for CleanupServer` (POST `/v1/chat/completions`, system prompt + text, `temperature 0`, `max_tokens` = 2 × input tokens estimate capped at 512, timeout `FORMAT_TIMEOUT`), `impl Drop` (kill the process).
- `pub fn request_body(text: &str) -> serde_json::Value` and `pub fn parse_reply(json: &str) -> Option<String>` (strips any `<think>…</think>`).
- `pub fn server_exe(resource_dir: &Path) -> PathBuf` (`binaries/llama/llama-server.exe`).
- `scripts/fetch-llama.ps1` downloads `llama-b12655-bin-win-cpu-x64.zip`, checks its SHA-256, extracts `llama-server.exe` and its DLLs plus `LICENSE` into `src-tauri/binaries/llama/`.

- [ ] **Step 1: Failing tests:** `request_has_system_prompt_and_greedy_settings`; `parse_reply_reads_content_and_drops_think`; `parse_reply_none_on_garbage`; `#[ignore] server_formats_a_sentence` (needs `UTTER_CLEANUP_MODEL` and the fetched binaries; asserts Kevin's example).
- [ ] **Step 2:** FAIL. **Step 3:** implement; run the fetch script. **Step 4:** PASS, then `cargo test --lib formatting::client -- --ignored` with the round-4 model → PASS.
- [ ] **Step 5:** Commit `feat(formatting): bundled llama.cpp server client`.

### Task 5: Settings, commands, lifecycle

**Files:** Create `src-tauri/src/formatting/manager.rs`; modify `src-tauri/src/store/settings.rs` (`smart_formatting()`, `set_smart_formatting(bool)`, default false), `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`.

**Interfaces — Produces:**
- `pub struct FormattingManager` (managed state, `Arc`): holds `Mutex<Option<CleanupServer>>`, the download state, the store. `pub fn status(&self) -> FormattingStatus`; `pub fn set_enabled(&self, on: bool)` (on + model ready → start server on a background thread; off → stop); `pub fn start_download(&self, app: AppHandle)`; `pub fn remove_model(&self)`; `pub fn formatter(&self) -> Box<dyn Formatter>` (delegates to the running server; `None` while starting or stopped, never blocks waiting for the lock: `try_lock`).
- `#[derive(Serialize)] pub struct FormattingStatus { enabled: bool, published: bool, model: ModelState, size_bytes: u64 }`, `pub enum ModelState { Missing, Downloading { done: u64, total: u64 }, Ready, Starting, Running, Error { message: String } }`.
- Commands `formatting_status`, `formatting_set_enabled(on)`, `formatting_download`, `formatting_remove`; event `utter://formatting` (status) on every change.
- At startup: if enabled and model ready, start the server in the background.

- [ ] **Step 1: Failing tests:** `smart_formatting_defaults_off_and_roundtrips` (store); `formatter_is_none_until_server_runs` (manager with no server).
- [ ] **Step 2:** FAIL. **Step 3:** implement; wire `dictation.set_formatter(manager.formatter())` in `dictation_loop`; log `formatting: <outcome>, <ms> ms`. **Step 4:** PASS + full suite.
- [ ] **Step 5:** Commit `feat(formatting): settings, commands and server lifecycle`.

### Task 6: Settings > Formatting UI, credits

**Files:** Modify `src/lib/api.ts`, `src/pages/Settings.tsx` (new `src/components/Formatting.tsx`), `src/styles.css`, `README.md` (credits: Qwen3 Apache-2.0, llama.cpp MIT); add `src-tauri/binaries/llama/LICENSE` via the fetch script and `QWEN_LICENSE` next to the model in the release notes.

UI: section "Formatting" above "Microphone": switch "Smart formatting" (off); help "Adds quotes, numbered lists and self-corrections, e.g. It contains "is" and "is not". Runs on this PC; uses about 600 MB of memory while on."; model line: Missing → "Download (397 MB)" (disabled with "Not published yet" when `published` is false), Downloading → progress bar + percent + Cancel, Ready/Running → "Ready" + "Remove", Starting → "Starting…", Error → message + "Retry"; footer "Uses Qwen3-0.6B (Apache-2.0) and llama.cpp (MIT)."

- [ ] **Step 1:** Implement; `pnpm build` and `npx tsc --noEmit -p .` pass.
- [ ] **Step 2:** Manual (Kevin, demo profile, `UTTER_CLEANUP_MODEL` set to the round-4 file): switch on → Ready within a few seconds; dictate Kevin's example in Notepad → quoted; dictate a plain sentence → unchanged; dictate into Windows Terminal → not formatted; switch off → server process gone (Task Manager); restart Utter with it on → starts by itself.
- [ ] **Step 3:** Commit `feat(ui): smart formatting settings`.
