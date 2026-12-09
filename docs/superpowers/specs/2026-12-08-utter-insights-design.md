# Insights page — design

**Why:** Kevin wants a page like Wispr Flow's Insights ("Your usage" and "Your voice") in Utter:
a place to see how much you dictate, how fast, how consistently, where, and what your
dictation habits look like. Everything is worked out from data already stored on this PC.

**Decided with Kevin (2026-12-08)**
- New **Insights** item in the sidebar. A page with two tabs: **Your usage** and **Your voice**.
  No Leaderboard, no Desktop/Mobile split, no Share button (for now).
- **Your usage** tiles:
  - **Words per minute**, compared with typing (~40 wpm → "4× faster than typing"), not with
    other users. Nothing is uploaded, so there is no percentile.
  - **Fixes**: words you corrected in dictations, and words added to the dictionary.
  - **Total words dictated**, % change this month vs last month, and a fun comparison
    ("about 2 novels").
  - **Where you dictate**: top apps by name with % bars, plus "other apps". Not Flow's
    categories (AI prompts / emails…), because a hand-made app→category list would guess wrong.
  - **Streak**: current streak, longest streak, and a GitHub-style calendar of about the last
    5 months, shaded by words that day; days in the current streak are outlined.
- **Your voice** cards:
  - **Voice profile**: a name ("Night Owl Builder") plus one or two sentences, **written from
    templates** filled with your stats (peak hours, top apps, average dictation length). No AI.
  - **Catchphrase**: the short phrase (3–6 words) you repeat most.
  - **Most used word**: filler/stop words ("the", "and", "so"…) skipped.
  - **Most corrected word**: the original word you change most when fixing a dictation.
  - **Peak time & place**: busiest hour of the week and top app, e.g. "Monday at 10pm", with a
    template sentence.
- Footer: "Based only on dictations stored on this PC."
- Follows the chosen theme like the rest of Utter.

**Approaches**
- **Chosen:** Rust computes one `Insights` bundle per request from SQLite (like `history_stats`
  today); React only draws it. Rust already has `cargo test` and the word-diff used for
  corrections; templates live in Rust so they are tested too.
- Rejected: computing in the page — ships the whole history over IPC every open and has no test
  runner.
- Rejected: storing running totals — more to keep correct for speed nobody needs (computing over
  years of history takes milliseconds).

**Constraints:** offline only; no new heavy dependencies; days counted in the user's time zone
(same `tz_offset_min` as Home stats); deleted dictations simply drop out of the numbers.

**Empty / thin data:** every tile has a sensible empty state (e.g. "Dictate a few times to see
this"). Voice cards need a minimum before showing (e.g. catchphrase needs a phrase said at least
3 times; profile needs ~10 dictations).

**Builder's calls:** profile names and template wording; stop-word list; catchphrase scoring;
"novel" size (~90k words); number of apps before "other"; calendar colour steps from the accent;
tile layout at narrow widths; friendly app names reuse `appLabel`.

**Non-goals:** comparing with other users; AI-written text; sharing/exporting; mobile.
**Anti-goals:** anything leaving the PC; numbers that disagree with the Home stats panel.
