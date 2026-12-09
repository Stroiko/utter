# Shortcuts design

Settings > Shortcuts, modeled on Wispr Flow's: a row "Hold Ctrl + Win and speak." with Change, which
opens a dialog to change each shortcut.

| Shortcut | Default | Behaviour |
|---|---|---|
| Push to talk | Ctrl + Win | Hold to dictate, let go to paste. Any other key cancels (Ctrl+Win+Left etc.). |
| Hands-free | Ctrl + Win + Space | Press to start, press again (or push to talk) to stop, Esc cancels. Tapping Space while holding push to talk locks it on without restarting. |
| Paste last transcript | Alt + Shift + Z | Pastes the latest dictation (the user's fixed version if edited). No text box: the copy card. |

## Rules (`hotkey::shortcut`)

- A shortcut is modifiers (Ctrl, Win, Alt, Shift; left/right the same) plus at most one other key.
- Refused: nothing, Esc (kept for cancelling), one modifier alone, a plain key that isn't F1–F24,
  Shift + a typing key.
- Two shortcuts can't be the same, and one can't be the start of another (it would go off first),
  except hands-free = push to talk + exactly one key.
- Stored as JSON in settings (`shortcuts`); anything unreadable or breaking the rules falls back to the
  defaults. Reset puts one back (all of them, if the default clashes with another changed one).

## Keyboard hook (`hotkey::chord`)

- Modifiers are never hidden from apps. The non-modifier key of a shortcut is (so Space or Z isn't
  typed), along with its key-up.
- Win or Alt in a shortcut: a mask key is injected so letting go doesn't open Start or a menu bar.
- `sync` corrects missed key-ups from the physical key state (secure desktop, elevated windows).
- Recording a new shortcut: the hook hides every key from Windows and reports them; done when all keys
  are let go; Esc alone cancels. Stops on Done, closing the dialog, the window losing focus, or after
  15 s. Injected input is ignored throughout, so it can only be set with a real keyboard.
