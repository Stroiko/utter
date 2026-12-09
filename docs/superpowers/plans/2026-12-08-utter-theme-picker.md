# Theme Picker Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Let users choose a ready-made theme or set their own primary / secondary / tertiary colours.

**Architecture:** `src-tauri/src/theme.rs` (pure, tested) maps a `Theme` to `Tokens`; the store keeps the choice; commands return/set it, update the window frame and background, and emit `utter://theme` with the tokens; each window applies them as CSS variables.

**Tech Stack:** Rust (serde), Tauri 2 commands/events, React.

**Spec:** `docs/superpowers/specs/2026-12-08-utter-theme-picker-design.md`

## Global Constraints
- Cream preset tokens equal today's `:root` values exactly.
- Derived text, muted text and accent-as-text reach ≥ 4.5:1 on page, card and sidebar.
- Colours cross the API as `#rrggbb`; anything else is rejected.
- No new dependencies.

## Review Focus
- A very light or very dark custom secondary (white, black): text still readable, cards still visible against the page.
- A custom primary equal to the background: buttons still visible (on-accent text readable).
- Switching themes while the "Add …?" prompt is open: it follows.
- Stored theme unreadable/garbled: falls back to Cream, never crashes.
- Startup with a dark theme saved: no cream flash.

---

### Task 1: Theme model and colour derivation (Rust)

**Files:** Create `src-tauri/src/theme.rs`; modify `src-tauri/src/lib.rs` (`pub mod theme;`).

**Interfaces — Produces:**
- `pub struct Rgb(u8,u8,u8)`; `Rgb::parse(&str) -> Option<Rgb>` (`#rrggbb`), `Rgb::hex(&self) -> String`, `Rgb::colorref(&self) -> u32` (0x00BBGGRR).
- `#[derive(Serialize, Deserialize)] #[serde(tag = "kind", rename_all = "lowercase")] pub enum Theme { Preset { id: String }, Custom { primary: String, secondary: String, tertiary: Option<String> } }`, `Default` = Cream.
- `pub struct Tokens(pub Vec<(&'static str, String)>)` with CSS names `--ink --sidebar --surface --line --text --muted --honey --honey-soft --honey-text --honey-ink --danger --danger-surface --scrollbar --scrollbar-hover`, plus `Tokens::get(name) -> Option<&str>`.
- `pub fn presets() -> Vec<PresetInfo>` (`id`, `name`, `swatches: [String; 3]`); `pub fn tokens(theme: &Theme) -> Tokens` (unknown preset or bad colours → Cream).
- `pub fn contrast(a: Rgb, b: Rgb) -> f64`.

- [ ] **Step 1: Failing tests:** `cream_preset_matches_the_approved_palette` (`--ink` `#f4e7d0`, `--honey` `#c47f17`, `--muted` `#6e5a3e`, …); `custom_text_is_readable_on_every_surface` for secondaries `#ffffff`, `#000000`, `#f4e7d0`, `#1e3a5f`, `#7f7f7f` and primaries `#ff0000`, `#ffff00`, `#000080` (text, muted, honey-text ≥ 4.5 on `--ink`, `--surface`, `--sidebar`; honey-ink ≥ 4.5 on `--honey`); `cards_stand_apart_from_the_page` (`--surface` ≠ `--ink`); `blank_tertiary_derives_a_sidebar`; `bad_input_falls_back_to_cream`; `rgb_parse_and_colorref`.
- [ ] **Step 2:** `cargo test --lib theme` → FAIL (module missing).
- [ ] **Step 3:** Implement. Derivation: light background (relative luminance > 0.4) → text near-black tinted toward the background, else near-white; surface = background mixed 40% toward white (light) or 8% toward white (dark); line = background mixed 15% toward text; muted = text mixed toward background, stepping back until ≥ 4.5 on the sidebar; honey-text = primary darkened/lightened until ≥ 4.5 on the page; honey-ink = black or white, whichever contrasts primary more; honey-soft = primary mixed 35% into background; scrollbar = 20%/32% toward text; danger fixed per light/dark.
- [ ] **Step 4:** `cargo test --lib theme` → PASS.
- [ ] **Step 5:** Commit `feat(theme): theme model and readable colour derivation`.

### Task 2: Storage, commands, window frame

**Files:** Modify `src-tauri/src/store/settings.rs` (`theme() -> Theme`, `set_theme(&Theme)`; JSON under key `theme`; unreadable → default), `src-tauri/src/window_frame.rs` (`hide_border(window, caption: Rgb)`; new `set_caption(window, Rgb)`), `src-tauri/src/commands.rs` (`theme_get() -> ThemeState { theme, tokens, presets }`, `theme_set(theme) -> ThemeState`: validate, save, set caption + main background, emit `utter://theme` with tokens), `src-tauri/src/lib.rs` (register; at startup apply stored theme's caption + background before `main.show()`).

**Interfaces — Consumes:** Task 1. **Produces:** commands `theme_get`, `theme_set`; event `utter://theme` (payload: `[[name, value], …]`).

- [ ] **Step 1: Failing tests:** `theme_defaults_to_cream_and_roundtrips`; `garbled_stored_theme_falls_back_to_cream`.
- [ ] **Step 2:** `cargo test --lib settings` → FAIL. **Step 3:** implement. **Step 4:** PASS + full `cargo test --lib`.
- [ ] **Step 5:** Commit `feat(theme): save the theme and apply it to the window frame`.

### Task 3: Applying tokens + Appearance settings

**Files:** Create `src/lib/theme.ts` (`applyTokens(tokens)`, `useTheme()` loads via `theme_get`, listens to `utter://theme`); modify `src/main.tsx`, `src/suggest/main.tsx` (apply on load + listen), `src/lib/api.ts` (types + calls), `src/pages/Settings.tsx` (Appearance: preset cards with three swatches; Custom card with three `<input type="color">`, tertiary with an "Auto" option; applies on change, saved), `src/styles.css` (cards; `:root` keeps Cream as the fallback).

- [ ] **Step 1:** Implement; `pnpm build` and `npx tsc --noEmit -p .` pass.
- [ ] **Step 2:** Manual (Kevin): each preset applies instantly (pages, top edge, scrollbar, prompt); Custom with a very dark and a very light background stays readable; restart keeps the choice with no flash; pill still dark.
- [ ] **Step 3:** Commit `feat(ui): Appearance settings with themes and custom colours`.
