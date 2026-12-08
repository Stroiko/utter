# Utter M2b "History, Home and saved audio" Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task (Kevin chose inline execution). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every dictation is kept in a local history shown on Home with stats; a misheard word can be fixed from history (which adds it to the dictionary); with the opt-in setting on, each dictation's audio is saved for 7 days so it can be re-transcribed (Retry) and, when Kevin marks it, used in a local real-voice accuracy benchmark.

**Architecture:** Two new SQLite tables (`dictations`, `settings`) in the existing `utter.db`. The dictation thread records each finished dictation and, when audio saving is on, writes a 16 kHz mono WAV next to the database. Retry sends a job to the dictation thread over the same channel as hotkey events, so the one warm model is never used by two threads. The UI gets a real Home page and a minimal Settings page.

**Tech Stack:** As in M2a. `hound` moves from dev-dependency to dependency (WAV read/write).

**Spec:** `docs/HANDOFF.md` (Layout, Features §5), `docs/superpowers/plans/2026-12-07-utter-m2-your-words.md` (Decisions table, M2b row).

## Global Constraints

Everything in the M1 and M2 plans' Global Constraints still applies. In addition:
- Audio saving is **off by default**. Saved audio is **deleted 7 days after the dictation**, except clips marked "Use for testing", which are kept until unmarked (then the 7-day rule applies from the original date).
- Turning audio saving off deletes every unmarked saved clip immediately. The UI says so before it happens.
- Audio and history stay on the PC: `%LOCALAPPDATA%\Utter\utter.db` and `%LOCALAPPDATA%\Utter\audio\<id>.wav`.
- `UTTER_DATA_DIR`, when set, replaces `%LOCALAPPDATA%\Utter` for the database and audio (not the model). This is how Kevin films with a clean demo profile: **never film his real history**.
- Logs carry ids and counts only: never transcript text, corrected text, or dictionary words. `bench_real` prints numbers and ids only unless run with `--show-text`.
- Recording history must not delay the paste: it happens after `on_ptt_up` returns.
- Retry must never block the hotkey: while a dictation is in progress it fails with "Finish dictating first".

## Review Focus

1. **Audio outliving its retention:** a crash between writing the WAV and updating the row, or a deleted row, leaves a file nobody tracks. Expect purge to also delete `.wav` files in the audio dir that no row references. Task 3 tests `purge_deletes_orphan_files`.
2. **Day boundaries for the streak:** dictations at 23:59 and 00:01 local are two days; no dictation yet today doesn't break yesterday's streak; a one-day gap does. Task 2 tests all three with a non-zero UTC offset.
3. **Fixing a word next to punctuation:** clicking "reducibility," and typing "Medusa" must give "Medusa," in the text and "Medusa" in the dictionary. Task 2 tests `replace_word_keeps_surrounding_punctuation`.
4. **Retry during a dictation:** expect an immediate "Finish dictating first", no waiting on the model, no change to the recording. Task 4 tests `retranscribe_refuses_while_recording`.
5. **The app and `bench_real` using the database at once:** expect neither to fail with "database is locked". Task 1 sets `busy_timeout`; `bench_real` opens read-only.

---

## Data model (decided here, used by every task)

```sql
-- migration 2
CREATE TABLE dictations (
  id          INTEGER PRIMARY KEY,
  created_at  INTEGER NOT NULL,          -- unix seconds
  text        TEXT    NOT NULL,          -- exactly what was pasted
  corrected   TEXT,                      -- user's fixed version, NULL until edited
  app         TEXT,                      -- foreground process name, e.g. "slack.exe"
  audio_ms    INTEGER NOT NULL,
  asr_ms      INTEGER NOT NULL,
  words       INTEGER NOT NULL,          -- text.split_whitespace().count()
  pasted      INTEGER NOT NULL,          -- 0 = left on clipboard
  audio_file  TEXT,                      -- file name inside the audio dir, NULL if not saved
  for_testing INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX dictations_created_at ON dictations(created_at);
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
```

Setting keys: `save_audio` = `"1"` / `"0"` (missing = off).

Stats definitions:
- **Total words:** sum of `words` over all rows.
- **Words per minute:** total words ÷ total `audio_ms` in minutes, rounded; `None` when total audio < 60 s.
- **Day streak:** consecutive local days with ≥ 1 dictation, ending today, or ending yesterday if there's none today yet. 0 if neither.

---

### Task 1: Store foundation + history and settings tables

**Files:**
- Modify: `src-tauri/src/store/mod.rs` (data dir, migrations, busy timeout)
- Create: `src-tauri/src/store/history.rs`, `src-tauri/src/store/settings.rs`

**Interfaces:**
- Produces:
  - `pub fn data_dir() -> PathBuf`: `UTTER_DATA_DIR` if set and non-empty, else `%LOCALAPPDATA%\Utter`. `default_db_path()` becomes `data_dir().join("utter.db")`; `pub fn audio_dir() -> PathBuf` = `data_dir().join("audio")`.
  - `Store::open_read_only(path: &Path) -> anyhow::Result<Store>` (no migrations; fails if the schema is older than the app's).
  - `pub struct NewDictation<'a> { pub created_at: i64, pub text: &'a str, pub app: Option<&'a str>, pub audio_ms: u64, pub asr_ms: u64, pub pasted: bool }`
  - `#[derive(Serialize)] pub struct HistoryEntry { pub id: i64, pub created_at: i64, pub text: String, pub corrected: Option<String>, pub app: Option<String>, pub audio_ms: u64, pub asr_ms: u64, pub words: u32, pub pasted: bool, pub has_audio: bool, pub for_testing: bool }`
  - `impl Store`:
    - `add_dictation(&self, d: &NewDictation) -> anyhow::Result<i64>`
    - `history(&self, search: Option<&str>, limit: u32) -> anyhow::Result<Vec<HistoryEntry>>` (newest first; search matches `text` or `corrected`, case-insensitive, `%`/`_` taken literally)
    - `dictation(&self, id: i64) -> anyhow::Result<Option<HistoryEntry>>`
    - `delete_dictation(&self, id: i64) -> anyhow::Result<Option<String>>` (returns the audio file name to delete)
    - `set_corrected(&self, id: i64, text: &str) -> anyhow::Result<()>`
    - `set_for_testing(&self, id: i64, on: bool) -> anyhow::Result<()>`
    - `set_audio_file(&self, id: i64, file: Option<&str>) -> anyhow::Result<()>`
    - `audio_file(&self, id: i64) -> anyhow::Result<Option<String>>`
    - `audio_files(&self) -> anyhow::Result<Vec<(i64, String, i64 /*created_at*/, bool /*for_testing*/)>>`
    - `testing_clips(&self) -> anyhow::Result<Vec<(i64, String /*audio file*/, String /*reference: corrected or text*/)>>`
    - `save_audio(&self) -> anyhow::Result<bool>`; `set_save_audio(&self, on: bool) -> anyhow::Result<()>`

- [ ] **Step 1: Failing tests** in `store/history.rs` and `store/settings.rs` (in-memory store):
  - `add_then_history_newest_first`: two rows, `history(None, 10)` returns the second first; `words` = 3 for "One two three."
  - `history_search_matches_text_and_corrected_and_escapes_wildcards`: rows "Ship the build", "100% done"; set_corrected on the first to "Ship the Medusa build". `history(Some("medusa"))` → 1 row; `history(Some("%"))` → only "100% done"; `history(Some("_"))` → 0 rows.
  - `history_limit_is_respected`
  - `delete_returns_audio_file_and_removes_row`
  - `set_for_testing_and_corrected_roundtrip`
  - `testing_clips_only_marked_with_audio_and_reference_prefers_corrected`
  - `save_audio_defaults_off_and_roundtrips`
  - In `store/mod.rs`: `migration_from_v1_keeps_dictionary_words` (create a v1 database by hand with one word, open with `Store::open`, word still there and `history` works); `data_dir_honours_utter_data_dir` (set the env var inside the test, restore it after; only this test touches it).
- [ ] **Step 2:** `cargo test store` → the new tests fail to compile.
- [ ] **Step 3:** Implement. Each migration runs inside one transaction together with its `user_version` bump. `init` sets `PRAGMA busy_timeout = 3000` and `PRAGMA journal_mode = WAL`. Move `hound` to `[dependencies]` now (Task 3 uses it).
- [ ] **Step 4:** `cargo test` → all pass (existing tests too).
- [ ] **Step 5:** Commit `feat(store): dictation history and settings tables`.

### Task 2: Pure helpers: stats and word fix

**Files:** Create `src-tauri/src/history/mod.rs` (module root), `src-tauri/src/history/stats.rs`, `src-tauri/src/history/edit.rs`. Modify `store/history.rs` (stats query).

**Interfaces:**
- Produces:
  - `pub fn local_day(unix_secs: i64, tz_offset_min: i32) -> i64`: `(unix_secs + tz_offset_min*60).div_euclid(86_400)`. `tz_offset_min` is minutes **east** of UTC (the UI sends `-new Date().getTimezoneOffset()`).
  - `pub fn day_streak(days_desc: &[i64], today: i64) -> u32` (`days_desc`: distinct local days, newest first)
  - `#[derive(Serialize)] pub struct Stats { pub total_words: u64, pub wpm: Option<u32>, pub streak_days: u32 }`
  - `Store::stats(&self, now: i64, tz_offset_min: i32) -> anyhow::Result<Stats>`
  - `pub fn replace_word(text: &str, index: usize, replacement: &str) -> Option<(String, String)>`: splits on whitespace; keeps the token's leading/trailing ASCII punctuation around the replacement; returns `(new_text, dictionary_word)` where `dictionary_word` is the trimmed replacement without surrounding punctuation. `None` if `index` is out of range or the cleaned replacement is empty.

- [ ] **Step 1: Failing tests:**
  - `streak_counts_consecutive_days_ending_today`: `day_streak(&[10, 9, 8, 6], 10) == 3`
  - `streak_survives_until_today_has_a_dictation`: `day_streak(&[9, 8], 10) == 2`
  - `streak_breaks_after_a_missed_day`: `day_streak(&[8, 7], 10) == 0`; `day_streak(&[], 10) == 0`
  - `local_day_splits_at_local_midnight`: offset −300 (UTC−5): 2026-12-08 04:59 UTC and 05:01 UTC are different local days; offset +60: 22:59 and 23:01 UTC differ.
  - `stats_totals_and_wpm`: rows with 30 + 90 words, 30 s + 60 s audio → total 120, wpm `Some(80)`; with only 30 s audio → `None`.
  - `replace_word_keeps_surrounding_punctuation`: `replace_word("On the reducibility, because", 2, "Medusa") == Some(("On the Medusa, because".into(), "Medusa".into()))`
  - `replace_word_allows_multi_word_replacement`: index 0 of "cloud code rocks" with "Claude Code" → `("Claude Code code rocks", "Claude Code")` (one token replaced)
  - `replace_word_rejects_out_of_range_and_blank`: index 9 → `None`; replacement `" ,, "` → `None`
- [ ] **Step 2:** Run, see them fail.
- [ ] **Step 3:** Implement. `Store::stats` reads `created_at` for all rows, maps through `local_day`, dedups and passes to `day_streak` with `local_day(now, tz)`.
- [ ] **Step 4:** `cargo test history` → pass.
- [ ] **Step 5:** Commit `feat(history): stats and word-fix helpers`.

### Task 3: Saved audio: WAV files, recording, retention

**Files:** Create `src-tauri/src/audio/wav.rs`, `src-tauri/src/history/record.rs`, `src-tauri/src/history/retention.rs`.

**Interfaces:**
- Consumes: Task 1 store methods.
- Produces:
  - `audio::wav::write_16k_mono(path: &Path, samples: &[f32]) -> anyhow::Result<()>` (16-bit PCM, clamped) and `read_16k_mono(path: &Path) -> anyhow::Result<Vec<f32>>` (rejects other rates/channels)
  - `pub struct Finished<'a> { pub text: &'a str, pub app: Option<&'a str>, pub audio_ms: u64, pub asr_ms: u64, pub pasted: bool, pub samples: &'a [f32] }`
  - `history::record(store: &Store, audio_dir: &Path, f: &Finished, now: i64) -> anyhow::Result<HistoryEntry>`: inserts the row; if `store.save_audio()`, writes `<id>.wav` into `audio_dir` (creating it) and sets `audio_file`. A WAV write failure is logged and the row is kept without audio.
  - `pub const AUDIO_RETENTION_SECS: i64 = 7 * 86_400;`
  - `history::purge_audio(store: &Store, audio_dir: &Path, now: i64) -> anyhow::Result<usize>`: deletes clips older than retention that aren't `for_testing`, clears their `audio_file`, and deletes `.wav` files in `audio_dir` that no row references. Returns the number of files deleted.
  - `history::turn_off_audio(store: &Store, audio_dir: &Path) -> anyhow::Result<usize>`: `set_save_audio(false)`, then deletes every unmarked clip.
  - `history::delete(store: &Store, audio_dir: &Path, id: i64) -> anyhow::Result<()>`: row + its file.

- [ ] **Step 1: Failing tests** (temp dir per test, removed at the end):
  - `wav_roundtrip_is_close`: 1,600 samples of a sine → read back, max error < 1e-4.
  - `record_without_save_audio_writes_no_file`
  - `record_with_save_audio_writes_id_wav_and_sets_has_audio`
  - `purge_deletes_old_unmarked_keeps_recent_and_marked`: three clips at now−8 d (unmarked), now−8 d (marked), now−1 d → only the first file is gone, its row has `has_audio == false`.
  - `purge_deletes_orphan_files`: a stray `999.wav` in the dir → deleted; a non-`.wav` file is left alone.
  - `turn_off_audio_deletes_unmarked_now`
  - `delete_removes_row_and_file`
- [ ] **Step 2:** Run, see them fail.
- [ ] **Step 3:** Implement. File names are always `format!("{id}.wav")`; never join a path from user input.
- [ ] **Step 4:** `cargo test` → pass.
- [ ] **Step 5:** Commit `feat(history): opt-in saved audio with 7-day retention`.

### Task 4: Pipeline and dictation thread: record history, Retry jobs

**Files:** Modify `src-tauri/src/pipeline/mod.rs`, `src-tauri/src/lib.rs`. Create `src-tauri/src/engine.rs`.

**Interfaces:**
- Consumes: `history::record`, `history::purge_audio`, `audio_dir()`.
- Produces:
  - `DictationResult` gains `pub app: Option<String>` (from the key-down `Target`) and `pub samples: Vec<f32>`.
  - `Dictation::retranscribe(&mut self, samples: &[f32], vocabulary: &[String]) -> anyhow::Result<String>`: error `"Finish dictating first"` unless `Idle`; otherwise transcribes and returns trimmed text. Does not change state or paste.
  - `engine.rs`: `pub enum Work { Hotkey(HotkeyEvent), Retranscribe { samples: Vec<f32>, reply: mpsc::Sender<anyhow::Result<String>> } }` and `#[derive(Clone)] pub struct Engine { tx: mpsc::Sender<Work> }` with `Engine::retranscribe(&self, samples: Vec<f32>) -> anyhow::Result<String>` (waits ≤ 30 s for the reply; error "Utter is still starting" if the thread isn't up). The current dictionary is read on the dictation thread, the same way dictations read it.
  - Event `utter://dictation` with a `HistoryEntry` payload after each recorded dictation.

- [ ] **Step 1: Failing tests** in `pipeline/mod.rs`:
  - `result_carries_samples_and_app` (16,000 samples, `Some("notepad.exe")`)
  - `retranscribe_when_idle_uses_given_vocabulary_and_does_not_paste`
  - `retranscribe_refuses_while_recording`: after `on_ptt_down`, returns `Err` with "Finish dictating first"; a following `on_ptt_up` still pastes normally.
- [ ] **Step 2:** Run, see them fail.
- [ ] **Step 3:** Implement `pipeline` changes and `engine.rs`.
- [ ] **Step 4:** In `lib.rs`:
  - create the `Work` channel before setup returns and `app.manage(Engine { tx })`; a forwarder thread maps the hook's `HotkeyEvent`s into `Work::Hotkey`;
  - after a `PttUp` result, call `history::record` (with `now`), emit `utter://dictation`, log `history: recorded #{id} ({words} words, audio saved: yes/no)`. Errors are logged and reported as `ErrorKind::Storage`; they never stop dictation;
  - `Work::Retranscribe` runs `dictation.retranscribe` with the current dictionary and replies;
  - run `purge_audio` once at startup and then hourly from the tick branch; log the count only.
- [ ] **Step 5:** `cargo test` → pass. `pnpm tauri dev`, dictate twice, confirm the two `history: recorded` log lines.
- [ ] **Step 6:** Commit `feat: record each dictation and run Retry jobs on the dictation thread`.

### Task 5: Tauri commands + TS API

**Files:** Modify `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` (handler list), `src/lib/api.ts`.

**Interfaces (command → TS function, all errors as plain sentences):**

| Command | Args | Returns | Notes |
|---|---|---|---|
| `history_list` | `search: Option<String>` | `Vec<HistoryEntry>` | limit 200 |
| `history_stats` | `tz_offset_min: i32` | `Stats` | |
| `history_delete` | `id` | `()` | via `history::delete` |
| `history_fix_word` | `id, index: usize, replacement` | `HistoryEntry` | `replace_word` on `corrected` ?? `text`; `set_corrected`; `add_word(dict_word, WordSource::History)` |
| `history_set_corrected` | `id, text` | `HistoryEntry` | trimmed, non-empty |
| `history_set_testing` | `id, on: bool, reference: Option<String>` | `HistoryEntry` | `on` requires saved audio ("Turn on audio saving to use this clip for testing") and a non-empty reference, saved as `corrected` |
| `history_retry` | `id` | `String` | `#[tauri::command(async)]`; reads `<id>.wav`, `Engine::retranscribe`; "No saved audio for this dictation" if none |
| `settings_get` | — | `{ save_audio: bool }` | |
| `settings_set_save_audio` | `on: bool` | `{ save_audio: bool }` | off → `history::turn_off_audio` |

`api.ts` adds `HistoryEntry`, `Stats`, `history.*`, `settings.*` and `onDictation(handler)` for `utter://dictation`. `history.stats()` sends `-new Date().getTimezoneOffset()`.

- [ ] **Step 1:** Implement the commands as thin wrappers (logic lives in Tasks 1–3). Log only ids and counts.
- [ ] **Step 2:** `cargo test` and `pnpm build` → pass.
- [ ] **Step 3:** Commit `feat: history and settings commands`.

### Task 6: Home page

**Files:** Create `src/pages/Home.tsx`, `src/components/HistoryRow.tsx`, `src/components/StatsPanel.tsx`. Modify `src/App.tsx` (Home becomes the default page and is no longer a placeholder), `src/styles.css`.

Requirements (layout from the handoff, our own copy):
- Header "Welcome back". A search field above the list (filters through `history.list(search)`, debounced 200 ms).
- The list is grouped by local day ("Today", "Yesterday", then e.g. "Mon, Dec 7"). Each row: time on the left, text on the right (`corrected` if set), a small app label (`slack.exe` → "Slack": strip `.exe`, capitalize), and a "left on clipboard" tag when `pasted` is false.
- Row hover actions: **Copy** (`navigator.clipboard.writeText`), **Retry** (only when `has_audio`), **Use for testing** (only when `has_audio`), **Delete** (asks "Delete this dictation?" inline).
- **Fix a word:** each word in the row text is a button. Clicking opens a small inline editor "Should be: [ ]" with Save. Save calls `history.fixWord`, updates the row and shows "Added 'X' to your dictionary". If the row has audio, it then runs Retry automatically and shows the result under the row.
- **Retry result:** shown under the row as "Now hears: …" with **Keep** (`history.setCorrected`) and **Dismiss**. While running: "Re-listening…".
- New dictations appear at the top live (`onDictation`), and stats refresh.
- Right panel: three stat cards: Total words, Words per minute ("—" when `null`, with "after a minute of dictation" below), Day streak. Footer "Powered by Parakeet".
- Empty state: "Hold Ctrl + Win and speak. Your dictations show up here, and they stay on this PC."

- [ ] **Step 1:** Build the components.
- [ ] **Step 2:** `pnpm build` passes.
- [ ] **Step 3:** Manual check in `pnpm tauri dev`: a dictation appears live; fix a word and see it in the Dictionary page tagged "history"; search finds it; delete removes it; stats change.
- [ ] **Step 4:** Commit `feat(ui): Home with history, stats and fix-a-word`.

### Task 7: Settings page (audio saving) + "Use for testing"

**Files:** Create `src/pages/Settings.tsx`, `src/components/TestingDialog.tsx`. Modify `src/App.tsx`, `src/components/HistoryRow.tsx`, `src/styles.css`.

Requirements:
- Settings shows one section, **Privacy**, with a toggle: "Save audio of my dictations". Helper text: "Lets you re-run a dictation after adding words to your dictionary. Audio stays on this PC and is deleted after 7 days." Default off.
- Turning it off asks first: "Turn off and delete saved audio? Clips marked for testing are kept." Confirm → `settings.setSaveAudio(false)`.
- **Use for testing** opens `TestingDialog`: a textarea prefilled with the row's text (`corrected` ?? `text`), the label "Type exactly what you said", and the note "Kept on this PC for your accuracy checks. Not deleted after 7 days until you unmark it." Save → `history.setTesting(id, true, reference)`. A marked row shows a "test clip" tag, and the action becomes **Unmark**.
- Other Settings items stay "Coming soon" text under the section.

- [ ] **Step 1:** Build it. `pnpm build` passes.
- [ ] **Step 2:** Manual check: turn audio on → dictate → the row shows Retry; mark it for testing; turn audio off → the marked clip still has Retry, an unmarked one doesn't; check the files in `%LOCALAPPDATA%\Utter\audio` match.
- [ ] **Step 3:** Commit `feat(ui): audio saving setting and test clips`.

### Task 8: Word error rate + `bench_real`

**Files:** Create `src-tauri/src/eval.rs`, `src-tauri/examples/bench_real.rs`. Modify `docs/benchmarks.md`, `README.md` (one line under building from source).

**Interfaces:**
- `pub fn normalize_words(text: &str) -> Vec<String>`: lowercase, strip ASCII punctuation except inner apostrophes and hyphens, split on whitespace.
- `pub fn word_errors(reference: &str, hypothesis: &str) -> (usize /*edits*/, usize /*reference words*/)`: word-level Levenshtein over `normalize_words`.
- `bench_real` usage: `cargo run --release --example bench_real -- [--show-text]`. It opens `default_db_path()` read-only and reads `testing_clips()` and `words()`. Each clip runs twice: with an empty dictionary and with the current dictionary. It prints one line per clip (`#id  audio 4.2 s  no-dict 2/31 errors  dict 0/31 errors`) and a total line: word accuracy = `1 − Σedits / Σwords` for each column, as a percentage with one decimal. Without `--show-text`, no text is printed. With no marked clips it prints "No clips marked for testing yet." and exits 0.

- [ ] **Step 1: Failing tests** in `eval.rs`:
  - `identical_texts_have_no_errors`: "Ship the Medusa build." vs "ship the medusa build" → `(0, 4)`
  - `substitution_insertion_deletion_each_count_one`: ref "a b c", hyp "a x c d" → `(2, 3)`; hyp "a c" → `(1, 3)`
  - `empty_hypothesis_counts_every_reference_word`: `(3, 3)`
  - `apostrophes_and_hyphens_stay_inside_words`: "don't re-run" normalizes to `["don't", "re-run"]`
- [ ] **Step 2:** Run, see them fail. **Step 3:** Implement. **Step 4:** pass.
- [ ] **Step 5:** Write `bench_real.rs`. Run it against a `UTTER_DATA_DIR` demo profile where 2 clips were marked during Task 7's manual check. Expect it to print numbers. Add a "Real-voice test set" section to `docs/benchmarks.md` that records clip count and accuracy only.
- [ ] **Step 6:** Commit `feat: word error rate and bench_real for marked clips`.

---

**M2b done when:**
- `cargo test` (plus `--include-ignored` with the model) and `pnpm build` pass.
- The 🎥 demo works on a demo profile (`UTTER_DATA_DIR`), not Kevin's real history:
  1. Dictate a few sentences, and they appear on Home with stats.
  2. Fix a misheard word, and it shows up in the Dictionary.
  3. With audio saving on, the automatic Retry now hears the word right.
- `bench_real` reports accuracy for marked clips.
- A fresh reviewer has checked the branch against Global Constraints and Review Focus.
