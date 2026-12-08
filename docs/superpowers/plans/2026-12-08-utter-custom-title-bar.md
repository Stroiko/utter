# Custom Title Bar Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Hide the Windows frame on Utter's main window and draw our own title strip and window buttons, so no accent-coloured border shows.

**Architecture:** The main window becomes undecorated (shadow and rounded corners kept, DWM border colour set to none from Rust at startup). A React `TitleBar` sits across the top of the main column: an empty `data-tauri-drag-region` strip plus minimise / maximise-restore / close buttons that call the Tauri window API.

**Tech Stack:** Tauri 2.13 (`decorations`, `data-tauri-drag-region`, `@tauri-apps/api/window`), `windows` 0.62 (`Win32_Graphics_Dwm`), React 19.

**Spec:** `docs/superpowers/specs/2026-12-08-utter-custom-title-bar-design.md`

## Global Constraints

- No coloured frame around the main window, whatever the Windows accent settings.
- The window still moves (drag the top strip), maximises (button or double-click the strip), minimises, closes (quits Utter, as today) and resizes from its edges.
- No flash of a different colour on open: window background = `--ink` `#191723`.
- No title-bar icons beyond the three window buttons; no new npm or crate dependencies (only a new `windows` feature).
- Suggestion prompt and listening pill windows unchanged.

## Review Focus

- Maximised window: the restore icon shows, and the buttons stay reachable at the top edge (no content hidden under the strip).
- Maximise state changed outside our button (double-click, Win+Up, edge snap): the icon still matches.
- Keyboard: the three buttons are reachable with Tab and have accessible names.
- Text selection or clicks on page content near the top are not swallowed by the drag region (only the strip drags).
- High-contrast / light mode is out of scope; the strip must still be visible on the dark theme only.

---

### Task 1: Borderless main window with custom title bar

**Files:**
- Modify: `src-tauri/tauri.conf.json` (main window: `"decorations": false`, `"backgroundColor": "#191723"`, `"label": "main"`)
- Modify: `src-tauri/Cargo.toml` (add `"Win32_Graphics_Dwm"` to the `windows` features)
- Create: `src-tauri/src/window_frame.rs` — `pub fn hide_border(window: &tauri::WebviewWindow)`: calls `DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &DWMWA_COLOR_NONE, 4)`; logs a warning on failure, never panics.
- Modify: `src-tauri/src/lib.rs` (`pub mod window_frame;` and call `hide_border` on the `main` window in `setup`)
- Modify: `src-tauri/capabilities/default.json` (add `core:window:allow-start-dragging`, `core:window:allow-minimize`, `core:window:allow-toggle-maximize`, `core:window:allow-internal-toggle-maximize`, `core:window:allow-close`, `core:window:allow-is-maximized`)
- Create: `src/components/TitleBar.tsx` — `export function TitleBar()`: drag strip + three buttons; tracks `isMaximized()` on mount and on `onResized`.
- Modify: `src/App.tsx` (render `<TitleBar />` at the top of `.main`), `src/styles.css` (strip 40 px, buttons 46×40, close turns `--danger` on hover; sidebar padding-top so the logo sits level with the strip)

**Interfaces:**
- Produces: `window_frame::hide_border(&WebviewWindow)`; React `TitleBar` (no props).

- [ ] **Step 1:** Apply the config, capability and Cargo feature changes; implement `hide_border` and call it in `setup`.
- [ ] **Step 2:** Run `cargo build` in `src-tauri`. Expected: builds with no warnings from the new module.
- [ ] **Step 3:** Implement `TitleBar` and the styles; buttons are `<button>` with `aria-label` "Minimise", "Maximise"/"Restore", "Close" and SVG icons (stroke `currentColor`).
- [ ] **Step 4:** Run `pnpm build` and `npx tsc --noEmit -p .`. Expected: both pass.
- [ ] **Step 5:** Run `cargo test --lib` in `src-tauri`. Expected: all existing tests pass (no Rust logic is testable here without a window; the checks are manual).
- [ ] **Step 6:** Manual (Kevin): launch with the demo profile. No red frame; drag the strip to move; double-click maximises and the icon flips; Win+Up / snapping keeps the icon right; minimise, restore, close (Utter quits); resize from each edge; dictate once (paste still lands in the target app).
- [ ] **Step 7:** Commit `feat(ui): borderless window with a custom title bar`.
