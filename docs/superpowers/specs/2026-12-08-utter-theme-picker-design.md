# Theme picker — design

**Why:** Kevin wants anyone to pick how Utter looks. Every theme is the same few colours; a
Custom option lets people set those colours themselves.

**Decided with Kevin (2026-12-08)**
- A theme is three colours: **primary** = accent (buttons, highlights, active nav, logo bars);
  **secondary** = page background (cards, hairlines, hover shades derived from it);
  **tertiary** (optional) = sidebar (blank = a shade of the background).
- Text colour is never picked: dark or light is chosen from the background, and muted text and
  accent-as-text are nudged until they read (WCAG AA, 4.5:1) — the guard rail for custom themes.
- Ready-made themes: **Cream** (default, the approved palette exactly), **Dark** (Utter's previous
  look), plus two more. A **Custom** card with three colour pickers.
- Lives in a new **Appearance** section in Settings; the choice is saved and applies at once,
  including the window's top edge, scrollbars and the "Add …?" prompt. The listening pill stays
  dark.

**Approaches**
- **Chosen:** theme logic in Rust. One pure function turns a theme (three colours) into the full
  token set; presets carry hand-tuned token sets (so Cream stays exactly as approved), Custom is
  derived. Rust owns storage, the Windows frame colour and the window background (no wrong-colour
  flash on open), and sends tokens to every window, which only sets CSS variables. Unit-tested
  with the existing `cargo test`.
- Rejected: colour maths in TypeScript — needs a new test runner, and Rust needs the colours anyway
  for the frame and startup background, so it would be computed twice.
- Rejected: free choice of every token — too easy to make unreadable; Kevin chose three colours.

**Builder's calls:** names and colours of the two extra presets; exact derivation ratios; swatch
card layout; how live the custom pickers are (apply while dragging vs on release).
**Non-goals:** theming the listening pill; per-app themes; importing/exporting themes.
**Anti-goals:** a custom theme with unreadable text; a flash of the wrong theme on open.
