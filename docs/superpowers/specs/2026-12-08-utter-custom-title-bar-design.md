# Custom title bar (borderless window) — short design

**Why:** with Windows' "show accent colour on title bars and borders" on, Utter's main window gets the
user's accent frame (red on Kevin's PC). Wispr Flow hides the Windows frame and draws its own top
bar, so it looks borderless. Kevin wants that look.

**Approaches**
- A. Keep the Windows title bar; turn off its border and colour it to match. Small, keeps all
  Windows behaviour, but still a separate title-bar strip.
- B. **Chosen (Kevin):** hide the Windows frame and draw our own title strip and window buttons.
  Closest to the reference; costs rebuilding drag/maximise behaviour and loses the Snap Layouts
  hover flyout.

**Design**
- Main window: `decorations: false`, Windows shadow and rounded corners kept, DWM border colour set to
  "none" so no accent frame shows; startup background matches the app (`--ink`).
- Sidebar (logo + nav) runs to the top edge.
- A thin top strip over the main area is the drag region (`data-tauri-drag-region`; double-click
  maximises). Minimise, maximise/restore (icon follows state) and close buttons at the top right,
  drawn in Utter's style. Close quits Utter as today.
- Edge resizing stays.

**Goals:** no coloured frame; looks like one dark surface; window still moves, maximises, minimises,
closes and resizes as expected.
**Non-goals:** title-bar icons (bell, theme) until they do something; the Snap Layouts flyout
(Win+Z and edge-drag snapping still work); changes to the prompt and pill windows (already
frameless).
**Anti-goals:** a window that can't be moved, resized or closed; any flash of a different colour on
open.

**Calls left to the builder:** exact strip height and button sizing, icon drawing, focus/hover styles,
the Tauri permissions the buttons need.
