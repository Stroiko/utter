# Cream Theme Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Make the approved warm cream palette Utter's default look.

**Architecture:** Token swap in `src/styles.css` `:root`, plus replacing hard-coded dark-only colours; the pill gets fixed dark colours of its own.

**Tech Stack:** CSS custom properties, Tauri config.

**Spec:** `docs/superpowers/specs/2026-12-08-utter-cream-theme-design.md`

## Global Constraints
- Palette values exactly as the spec lists them.
- Body text and muted text readable on cream (WCAG AA for body text).
- Listening pill unchanged in look (dark).

## Review Focus
- Leftover dark-only colours (anything hard-coded) that now clash on cream.
- Honey used as *text* colour on cream (contrast).
- Focus outlines still visible.
- The pill, which shares styles.css, must not pick up cream tokens.
- Window startup colour matches so there's no dark flash.

---

### Task 1: Cream palette

**Files:** Modify `src/styles.css` (`:root` tokens, `.sidebar`, active nav, `.btn-danger`, `.dialog::backdrop`, `.app-error`, `.indicator*`), `src-tauri/tauri.conf.json` (`backgroundColor`).

- [ ] **Step 1:** Swap tokens and fix the hard-coded colours listed above.
- [ ] **Step 2:** `pnpm build` and `npx tsc --noEmit -p .` pass; `grep` shows no remaining dark-only hex values outside the pill.
- [ ] **Step 3:** Manual (Kevin): Home, Dictionary, Settings, the testing dialog and the "Add …?" prompt look right on cream; pill still dark.
- [ ] **Step 4:** Commit `feat(ui): warm cream theme as the default`.
