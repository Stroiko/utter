# Insights Page Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An Insights page with "Your usage" and "Your voice" tabs, computed locally from dictation history.

**Architecture:** A pure Rust module `insights` turns history rows into one serialisable `Insights` bundle (numbers + template text). `Store::insight_rows()` feeds it; command `insights_get(tz_offset_min)` returns it. React draws it on a new sidebar page.

**Tech Stack:** Rust (rusqlite, serde, cargo test), React 19 + TypeScript, plain CSS with theme tokens.

**Spec:** `docs/superpowers/specs/2026-12-08-utter-insights-design.md`

## Global Constraints

- Offline only; no new crates or npm packages.
- Days in the user's time zone: `local_day(unix, tz_offset_min)` from `history::stats`.
- Must agree with Home stats: same total words, same WPM formula (`words ÷ audio minutes`, `None` under 60 000 ms), same streak (`day_streak`).
- Typing baseline 40 wpm; novel = 90 000 words.
- Text from a dictation = `corrected` when present, else `text`.
- Footer copy: "Based only on dictations stored on this PC."

## Review Focus

- Empty history: every tile renders an empty state, no NaN / divide-by-zero → test `insights_on_empty_history`.
- Dictations with no app (`app = NULL`): grouped as "Unknown app", never crash → test `apps_group_missing_app`.
- Time zones near midnight: peak hour and calendar use local time → test `peak_uses_local_time`.
- Rewrites (a corrected text totally different): corrected-word counting stays bounded → test `corrected_words_counts_removed_words_only`.
- Punctuation/case: "So," and "so" are one word → test `top_word_ignores_case_and_punctuation`.

---

### Task 1: Rust `insights` module (pure computation)

**Files:**
- Create: `src-tauri/src/insights/mod.rs` (types, `compute`, app labels), `src-tauri/src/insights/usage.rs`, `src-tauri/src/insights/voice.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod insights;`)

**Interfaces:**
- Consumes: `crate::history::{local_day, day_streak}`, `crate::history::strip_edges`.
- Produces:
  ```rust
  pub struct InsightRow { pub created_at: i64, pub text: String, pub corrected: Option<String>, pub app: Option<String>, pub audio_ms: u64, pub words: u32 }
  pub fn compute(rows: &[InsightRow], dictionary_words: u32, now: i64, tz_offset_min: i32) -> Insights
  pub fn app_label(exe: &str) -> String
  // Serialize (snake_case):
  Insights { usage: Usage, voice: Voice }
  Usage { dictations: u32, total_words: u64, wpm: Option<u32>, times_faster: Option<f32>,
          words_30d: u64, words_prev_30d: u64, change_pct: Option<i32>, novels: f32,
          words_corrected: u32, dictionary_words: u32,
          streak_days: u32, longest_streak: u32,
          calendar_start: i64 /* local day, a Sunday */, today: i64, calendar: Vec<u32> /* words per day, start..=today */,
          apps: Vec<AppShare>, apps_used: u32 }
  AppShare { label: String, words: u64, pct: u32 }   // top 5, then "Other apps" if any remain
  Voice { profile: Option<Profile>, catchphrase: Option<String>, top_word: Option<String>,
          top_corrected: Option<String>, peak: Option<Peak> }
  Profile { name: String, summary: String }
  Peak { weekday: u8 /* 0 = Sunday */, hour: u8, app: Option<String>, title: String /* "Monday at 10pm" */, summary: String }
  ```

Decisions:
- `change_pct` = round((30d − prev30d) / prev30d × 100); `None` when prev30d = 0. (Rolling 30 days, not calendar month, so it isn't negative on the 1st.)
- Calendar: 22 weeks; `calendar_start` = Sunday of the week 21 weeks before today's week. Weekday of local day `d` = `(d + 4).rem_euclid(7)` (day 0 was a Thursday).
- Longest streak: longest run of consecutive distinct local days.
- Words corrected: per row with `corrected`, word-level LCS between original and corrected (lowercased, `strip_edges`); original words not in the LCS are "removed". Sum them; most corrected word = most-removed word.
- Top word: count tokens (lowercased, `strip_edges`, must contain a letter) over all rows, skipping a ~120-word English stop-word/filler list (includes "so", "um", "uh", "like", "yeah", "okay", "just", "really", "going"…). Ties → alphabetical.
- Catchphrase: 3–6-word n-grams, counted once per dictation; eligible if seen in ≥ 3 dictations and not all stop words; best = highest `count × n`, ties → more words, then alphabetical. Shown as the original words, first letter capitalised.
- Peak: dictation count per (weekday, hour) local; ties → earliest in week. `app` = most-used app label in that slot. Requires ≥ 5 dictations. `title` like "Monday at 10pm" ("12am", "12pm"). Summary: "{title} is when you talk the most, usually in {app}." (without app: "… talk the most.").
- Profile (≥ 10 dictations): name = `{time} {role}`. time from peak hour: 5–11 "Early Bird", 11–17 "Daytime", 17–22 "Evening", else "Night Owl". role from top app's exe: code editors/terminals/T3/Claude/Cursor → "Builder"; slack/teams/discord/whatsapp/telegram → "Messenger"; outlook/word/notion/obsidian → "Writer"; browsers → "Explorer"; else "Talker". Summary: "You dictate most {in the morning|during the day|in the evening|late at night}, mostly into {A} and {B}. Your dictations average {n} words, {quick notes|full thoughts|long-form explanations}." (<15, 15–50, >50 average words).
- `app_label` map: code.exe→VS Code, cursor.exe→Cursor, windowsterminal.exe→Terminal, msedge.exe→Edge, chrome.exe→Chrome, firefox.exe→Firefox, winword.exe→Word, outlook.exe→Outlook, slack.exe→Slack, ms-teams.exe→Teams, discord.exe→Discord, claude.exe→Claude, "t3 code.exe"/t3code.exe→T3 Code, notepad.exe→Notepad; else basename with `.exe` dropped, first letter upper. `None` app → "Unknown app".

- [ ] **Step 1: Write failing tests** in each file: `insights_on_empty_history` (all zero/None, calendar has 147–154 zeros), `totals_match_home_stats` (compare against `Store::stats`), `change_pct_rolling_30_days`, `longest_streak_finds_longest_run`, `calendar_starts_on_sunday_and_ends_today`, `apps_top5_then_other`, `apps_group_missing_app`, `corrected_words_counts_removed_words_only` ("ship the reducibility build" → "ship the Medusa build" = 1 removed "reducibility"), `top_word_ignores_case_and_punctuation`, `catchphrase_needs_three_dictations`, `peak_uses_local_time` (same instant, tz 0 vs −300 → different hour), `peak_title_formats_12h`, `profile_needs_ten_dictations`, `profile_night_owl_builder`.
- [ ] **Step 2:** `cargo test --lib insights` → fails to compile.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test --lib insights` → all pass.
- [ ] **Step 5:** Commit `feat(insights): compute usage and voice insights`.

### Task 2: Store query + Tauri command

**Files:** Modify `src-tauri/src/store/history.rs`, `src-tauri/src/store/dictionary.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`.

**Interfaces:**
- `Store::insight_rows(&self) -> anyhow::Result<Vec<InsightRow>>` (oldest first).
- `Store::dictionary_count(&self) -> anyhow::Result<u32>`.
- `#[tauri::command] insights_get(db: Db, tz_offset_min: i32) -> Result<Insights, String>`, registered in `generate_handler!`.

- [ ] **Step 1:** Test `insight_rows_returns_all_rows_oldest_first` and `dictionary_count_counts_words`.
- [ ] **Step 2–4:** Implement, `cargo test --lib`, all pass.
- [ ] **Step 5:** Commit `feat(insights): insights_get command`.

### Task 3: Insights page (React)

**Files:**
- Modify: `src/lib/api.ts` (types mirroring Task 1, `insights.get()` sending `tzOffsetMin: -new Date().getTimezoneOffset()`), `src/components/Sidebar.tsx` (PageId `"insights"`, after Home, bar-chart icon), `src/App.tsx`, `src/styles.css` (an `/* Insights */` section using only theme tokens).
- Create: `src/pages/Insights.tsx` (header + tabs `role="tablist"`, refreshes on `onDictation`), `src/components/insights/UsageTab.tsx`, `VoiceTab.tsx`, `StreakCalendar.tsx`, `WpmGauge.tsx` (SVG half-ring, fill = min(wpm/200, 1)).

Layout (Your usage): row 1 = WPM gauge | Fixes | Total words (+ change chip, "≈ N novels"); row 2 = Where you dictate (bars) | Streak (title "N day streak", "Longest streak | M days", calendar 7 rows × 22 columns, month labels, 4 shades of `--honey` by quartile of non-zero days, current-streak days outlined, legend). Your voice: profile card full width, then catchphrase / top word / top corrected stacked left, peak card right. Empty states: "Dictate a few more times to see this." Grid collapses to one column under 760 px.

- [ ] **Step 1:** Implement.
- [ ] **Step 2:** `pnpm build` → no type errors.
- [ ] **Step 3:** Commit `feat(ui): Insights page`.

### Task 4: Verify

- [ ] `cargo test --lib` all green; `pnpm build` clean; run the app and look at both tabs with real history.
