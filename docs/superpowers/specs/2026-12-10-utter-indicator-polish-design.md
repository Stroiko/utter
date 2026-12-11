# Listening pill polish design

Kevin wants the pill that appears while dictating to look like a finished product, and its bars to
follow how loud he is speaking much more closely. Small change: the pill, its window, and the mic
level that feeds it. Nothing else in the app moves.

## Today

- All five bars get the same loudness number, each scaled by a fixed weight, so they move as one block.
- The level is the loudness of the latest few milliseconds of audio, read every 50 ms (20 times a
  second). Peaks between readings are lost, and the bars step instead of gliding.
- The pill is a flat 112×34 dark capsule with no shadow. It appears and disappears abruptly, and
  swaps to three pulsing dots while working.

## Approaches

1. **Scrolling loudness history.** Each bar is a moment in time, sliding left like a voice memo.
   Most faithful to loudness over time, but busier.
2. **Live centre meter, refined (picked by Kevin).** Bars stay in place and react now, tallest in
   the middle; more and thinner bars, wider quiet-to-loud range. Calmer, closest to today.
3. **Pitch bands.** Each bar is a frequency range. Dropped: Kevin asked for loudness, and it needs
   frequency analysis in the audio path for little gain.

## Goals

- Soft, normal and loud speech look clearly different; a pause looks like a pause.
- Motion is smooth at the screen's refresh rate, with no visible stepping.
- The pill reads as polished at a glance: depth, clean edges, a fade in and out.

Not doing: moving the pill, a mic icon or text label, theming it (it stays dark, since it floats
over other apps), auto-adjusting to the mic's volume (a quiet mic should look quiet), new settings.

## The pill

```
 listening, silent      ·  ·  ·  ·  ·  ·  ·  ·  ·
 soft speech            ·  ▂  ▃  ▄  ▅  ▄  ▃  ▂  ·
 loud speech            ▃  ▅  ▆  ▇  █  ▇  ▆  ▅  ▃
 working                ·  ·  ▂  ▃  ▂  ·  ·  ·  ·     (a low wave travelling left to right)
```

Kevin approved this after trying a live mockup (new and today's pill side by side, simulated
voice), ripple on. The rest below are my calls unless marked:

- **Bars:** 9 honey bars (was 5), 3 px wide with rounded ends, tallest in the middle. In silence
  each bar rests as a small dot, so "listening, nothing heard" is its own clear state.
- **Shape that follows the voice:** the centre bar shows loudness right now; each step outward shows
  it about 25 ms later (edges ~100 ms behind). Loudness ripples out from the middle, so a short
  syllable and a held loud vowel look different. Every bar is still real loudness, no random jitter.
- **Scale:** bars start moving just above room noise (about −50 dBFS) and fill at a raised voice
  (about −10 dBFS), with a slight curve so loud speech stands out. Fixed scale, tuned on the Shure.
- **Motion:** bars rise almost instantly and fall over about a fifth of a second, drawn every screen
  frame rather than once per level reading.
- **Capsule:** near-black, slightly see-through, a hairline light edge and a soft drop shadow. About
  the same footprint and the same spot on screen. The window grows invisibly around it to make room
  for the shadow; clicks still pass through.
- **In and out:** fades and lifts in over ~160 ms when dictation starts; fades out over ~160 ms when
  it ends (the window hides after the fade, and a new dictation during the fade cancels the hide).
- **Working:** the same bars settle to dots and a low wave travels across them, instead of swapping
  to three different dots.
- **Reduced motion:** no ripple, wave or fade; bars still show the level, working shows still dots
  (dimmed, so it doesn't look like silent listening).

## The level feed

- The mic keeps the **loudest moment since the last reading**, so no peak is lost between readings.
- Readings go to the pill about 33 times a second (every 30 ms, was 50 ms). Still only a number,
  never audio; still only while recording with the pill switched on.

## Checks

- Rust tests: the meter returns the peak since the last read and then resets; existing level-math
  and pill-state tests keep passing.
- `cargo test` and `pnpm build` pass.
- By eye in the running app: whisper, normal and loud speech give visibly different heights; a
  pause drops to dots; fade in and out; no stale frame flashes when the pill reappears; focus
  stays in the user's app.

## Left to the builder

Exact sizes, colours, timings and the loudness curve, tuned by eye against a real voice.
