# Cream theme as the default — short design

**Why:** Kevin wants Utter's base look to be a warm cream, paper-like theme instead of the current
dark one. A theme picker (anyone chooses their own theme) follows as a separate piece of work.

**Approved palette (mockup reviewed 2026-12-08, "warmer cream"):**
page `#F4E7D0`, sidebar `#EBDABD`, cards/inputs/dialogs `#FAF1E1`, hairlines `#E0CCAA`,
text `#30261A`, muted text `#6E5A3E` (darkened from the mockup's #806B4F to pass AA on the sidebar), honey accent `#C47F17`, soft honey (active nav) `#EDD3A2`,
text on honey `#3A2405`.

**Approaches**
- **Chosen:** swap the token values in `:root` (all colours already come from tokens), add the
  few tokens cream needs (`--sidebar`, `--honey-soft`), and replace the handful of hard-coded
  dark-only colours. Keeps one palette today and is exactly the seam the theme picker will use.
- Rejected: keeping dark as default and adding cream as an alternative now — that is the picker's
  job, and Kevin asked for cream as the base.

**Design**
- Main window and the "Add …?" prompt follow the cream tokens; `color-scheme: light`; window
  startup background `#F4E7D0`.
- Danger colour darkened for cream (`#B3261E`); error banner, delete button and dialog backdrop
  get cream-appropriate colours.
- The listening pill keeps its own fixed dark look (it floats over other apps and must stand out
  on any background).

**Non-goals:** the theme picker; a dark-mode toggle; new layout.
**Anti-goals:** text that fails contrast on cream; a dark flash when the window opens.
**Left to the builder:** exact error/backdrop tints, hover shades.
