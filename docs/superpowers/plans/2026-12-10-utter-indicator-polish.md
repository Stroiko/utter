# Listening Pill Polish Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The listening pill looks finished and its nine bars follow the speaker's loudness closely.

**Architecture:** The mic callback keeps the loudest level since the last read; a 30 ms ticker takes
it and sends it to the pill window. The pill eases toward it every screen frame, and each bar away
from the centre shows the eased value slightly later. The window grows by a transparent margin for
the shadow, and hides only after the pill has faded out.

**Tech Stack:** Rust (Tauri 2, cpal), React 19 + TypeScript, plain CSS. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-10-utter-indicator-polish-design.md` (approved by Kevin
after a mockup; the ripple stays on).

## Global Constraints

- Only a number leaves the audio path, never audio; sent only while recording with the pill on.
- The pill never takes focus and clicks pass through the whole window, margin included.
- The pill stays dark whatever the theme, in the same spot (14 px above the taskbar, centred).
- No new settings, no new dependencies, no network.
- Logs carry counts/status only.
- Commit as `kevin@stroikolabs.com` (the repo's configured identity). Do not push.

## Review Focus

1. **Key pressed again while the pill fades out:** the pill must come back and stay; the delayed
   hide must not fire. Test in Task 2 (`a_newer_state_cancels_a_pending_hide`).
2. **A bad sample (NaN/inf) from a driver:** the bars must not freeze; the reading is ignored.
   Test in Task 1 (`level_meter_ignores_readings_that_are_not_numbers`).
3. **Pill reappearing:** no flash of the previous dictation's bars or the working wave. Checked by
   eye in Task 4 (the pill ends every dictation fully transparent, and listening resets the bars).
4. **Pill switched off in Settings mid-dictation:** it hides, and the level stops, at the next
   dictation state change (not the instant the switch flips: Settings doesn't notify the pill).
   Existing behaviour, kept; the review flagged it and it is left for a follow-up.
5. **Reduced motion, and a screen at 150% scale:** bars still show the level without ripple, wave
   or fade; the shadow is not cut off at the sides or top. Checked by eye in Task 4.

---

### Task 1: The meter keeps the peak

**Files:**
- Modify: `src-tauri/src/audio/mod.rs` (`LevelMeter`, the audio callback, `end_session`, `start`, tests)
- Modify: `src-tauri/src/indicator.rs:67` (the one caller of `get`)

**Interfaces:**
- Produces: `LevelMeter::take(&self) -> f32` (the loudest level since the last `take`, then 0.0);
  private `LevelMeter::note(&self, v: f32)` and `LevelMeter::reset(&self)`. `get` and `set` are gone.

- [ ] **Step 1: Write the failing tests** (replace `level_meter_shares_its_value`)

```rust
#[test]
fn level_meter_keeps_the_peak_until_read() {
    let m = LevelMeter::default();
    let reader = m.clone();
    m.note(0.3);
    m.note(0.7);
    m.note(0.5);
    assert_eq!(reader.take(), 0.7);
    assert_eq!(reader.take(), 0.0, "reading clears it");
    m.note(0.4);
    m.reset();
    assert_eq!(reader.take(), 0.0);
}

#[test]
fn level_meter_ignores_readings_that_are_not_numbers() {
    let m = LevelMeter::default();
    m.note(0.2);
    m.note(f32::NAN);
    m.note(f32::INFINITY);
    m.note(-1.0);
    assert_eq!(m.take(), 0.2);
}
```

- [ ] **Step 2:** Run `cargo test --manifest-path src-tauri/Cargo.toml level_meter` and see them fail to compile.
- [ ] **Step 3: Implement.** `note` skips values outside `0.0..=1.0` (which also skips NaN and
  infinity), else `fetch_max` on the bits (bit order equals numeric order for non-negative floats).
  `take` is `swap(0)`. `reset` stores 0. The callback calls `note`; `start` and `end_session` call
  `reset`; the ticker calls `take`.
- [ ] **Step 4:** Run `cargo test --manifest-path src-tauri/Cargo.toml` and see everything pass.
- [ ] **Step 5:** Commit: `feat(indicator): the level meter keeps the peak between readings`.

### Task 2: Window, ticker and fade-out

**Files:**
- Modify: `src-tauri/src/indicator.rs`
- Modify: `src-tauri/src/copy_card.rs:17-18` (`BOTTOM` 58 → 60, comment: pill height 36)

**Interfaces:**
- Consumes: `LevelMeter::take`.
- Produces: event `utter://indicator` now carries `"listening" | "working" | "hidden"`;
  `utter://level` arrives every 30 ms.

Values: `TICK` 30 ms. Pill 96×36. Transparent margin around it for the shadow: 20 px each side,
12 px above, 14 px below (the old gap above the taskbar), so `WIDTH` 136, `HEIGHT` 62 and the window
sits flush on the work area's bottom edge (`MARGIN` goes away). `FADE` 200 ms (the CSS fade is 160 ms).

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn a_newer_state_cancels_a_pending_hide() {
    let epoch = Epoch::default();
    let hide = epoch.advance();
    assert!(epoch.is(hide), "nothing happened since: hide");
    epoch.advance(); // the key was pressed again during the fade
    assert!(!epoch.is(hide));
}
```

- [ ] **Step 2:** Run `cargo test --manifest-path src-tauri/Cargo.toml indicator` and see it fail to compile.
- [ ] **Step 3: Implement.** `Epoch(Arc<AtomicU64>)` with `advance(&self) -> u64` and
  `is(&self, n: u64) -> bool`; `Indicator` holds one and `on_state` advances it on every call.
  - Shown mode and enabled: as today (emit the mode; on `recording`, place and show).
  - No mode, enabled: emit `"hidden"`, then on a short-lived thread sleep `FADE` and hide the window
    only if the epoch is still the one from this call.
  - Not enabled: hide at once, as today.
- [ ] **Step 4:** Run `cargo test --manifest-path src-tauri/Cargo.toml` and see everything pass.
- [ ] **Step 5:** Commit: `feat(indicator): faster level ticks, room for a shadow, fade before hiding`.

### Task 3: The pill

**Files:**
- Create: `src/indicator/meter.ts` (the numbers and pure maths: no React, no DOM)
- Modify: `src/indicator/Indicator.tsx`, `src/lib/api.ts:191-201`, `src/styles.css` (the "Listening pill" block)

**Interfaces:**
- Consumes: the two events from Task 2.
- Produces (`meter.ts`):
  - `BARS = 9`, `WEIGHTS: number[]` = `[0.42, 0.6, 0.78, 0.92, 1, 0.92, 0.78, 0.6, 0.42]`
  - `fill(level: number): number`: the 0..1 level (−60..0 dBFS) to 0..1 bar fill; 0 at −50 dBFS,
    1 at −10 dBFS, raised to the power 1.25; anything not a finite number is 0.
  - `ease(current: number, goal: number, dtMs: number): number`: exponential, time constant 22 ms
    rising and 190 ms falling.
  - `class Trail { push(t: number, v: number): void; at(t: number): number; clear(): void }`:
    the centre bar's recent values (keeps 400 ms); `at` gives the latest value at or before `t`.
  - `wave(bar: number, tMs: number): number`: the working wave, a bump of height 0.34 crossing
    left to right every 1150 ms.
  - `RIPPLE_MS = 25`, `DOT_PX = 3`, `MAX_PX = 20`.

- [ ] **Step 1:** `api.ts`: `IndicatorMode` gains `"hidden"`; fix the `onMicLevel` comment (about 33 times a second).
- [ ] **Step 2:** Write `meter.ts` as above.
- [ ] **Step 3:** Rewrite `Indicator.tsx`. Starts `hidden`. Nine `<i className="indicator-bar">`
  always rendered; heights are written straight to the elements from one `requestAnimationFrame`
  loop that runs while the mode is not `hidden` (no React state per frame). Level events only set
  the goal. Bar `i` at distance `d` from the centre has height
  `DOT_PX + (MAX_PX * WEIGHTS[i] - DOT_PX) * trail.at(now - d * RIPPLE_MS)`; while working the goal
  is 0 and each bar takes the larger of that and the wave. Entering `listening` from `hidden`
  clears the trail and the eased value. With `prefers-reduced-motion`, every bar uses the current
  value (no ripple) and there is no wave. `aria-label` is "Listening" or "Working"; `aria-hidden`
  when hidden.
- [ ] **Step 4:** Rewrite the CSS block. `#root` gets padding `12px 20px 14px` (must match Task 2).
  Capsule: `rgba(21, 19, 27, 0.92)`, border `1px solid rgba(255, 255, 255, 0.1)`, shadow
  `0 4px 12px rgba(0,0,0,.3), 0 1px 3px rgba(0,0,0,.35), inset 0 1px 0 rgba(255,255,255,.06)`.
  Hidden by default (`opacity: 0; transform: translateY(6px) scale(.96)`), shown for
  `.indicator-listening` and `.indicator-working`, transition 160 ms. Bars 3 px wide, 4 px apart,
  rounded, gradient `#f7c66b → #eaa838`. Remove `.indicator-dot` and its keyframes. Reduced motion:
  no transition.
- [ ] **Step 5:** Run `pnpm build` and see it pass.
- [ ] **Step 6:** Commit: `feat(indicator): nine-bar centre meter with ripple, shadow and fades`.

### Task 4: Check it for real

- [ ] **Step 1:** `cargo test --manifest-path src-tauri/Cargo.toml` and `pnpm build` both pass.
- [ ] **Step 2:** Drive `indicator.html` in a browser with scripted `utter://indicator` and
  `utter://level` events (silent, soft, normal, loud, working, hidden, and listening again) and
  look at screenshots of each: heights differ clearly, silence is a row of dots, hidden is fully
  transparent, nothing is cut off.
- [ ] **Step 3:** Mark the spec's ripple line as confirmed by Kevin. Commit.
- [ ] **Step 4:** Hand to Kevin for the by-voice check in the running app (Review Focus 3 to 5):
  the level scale against his Shure, the fade, focus staying in his app.
