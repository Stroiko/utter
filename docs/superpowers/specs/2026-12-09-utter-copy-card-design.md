# Copy card design

When a dictation can't be pasted, Utter shows it in a small card bottom-centre (just above the
listening pill) with a Copy button, like Wispr Flow does. Nothing is lost.

## When the card shows

- **No text box** (`PasteOutcome::NoTextField`): before sending Ctrl+V, `paste::field` asks UI
  Automation what has keyboard focus in the target app. If it's clearly not a text box, no paste is
  sent and the clipboard isn't touched.
- **Paste may not have landed** (`LeftOnClipboard`: focus moved, modifiers held, input blocked):
  the text is already on the clipboard.

## Text box rules (`paste::field::classify`)

Checked on real windows (Chrome, Notepad, File Explorer) with a probe:

| Focused element | Verdict |
|---|---|
| Edit, or Document, not read-only (Chrome input/textarea, Notepad) | paste |
| Anything else exposing text, not read-only (Chrome contenteditable is a Group) | paste |
| Read-only Edit or Document (a Chrome page with nothing focused is a read-only Document) | card |
| Buttons, lists and list items, menus, tabs, trees, static text, title bars... | card |
| Pane, custom, window, unknown (games, canvas apps) | paste, as before |

- Explorer's file list claims an editable value (rename), so the rule goes by control type first.
- Chromium answers with a bare Pane while building its accessibility tree: retried twice, 150 ms apart.
- Terminals always paste. Focus in another process than the target: paste (not ours to judge).
- UI Automation timeouts are 300 ms; any failure pastes as before. The check takes ~12 ms.

## The card

Just the dictated text and a Copy button centred below it (no title or hint line, per Kevin). A
non-focusable, always-on-top window (`copycard`), so the user's app keeps focus. It hides after
12 s, or 4 s after the mouse leaves it, and stays while hovered. Copy uses a normal clipboard write
(it shows in Win+V history, since the user asked for it), turns the button's label into a check mark, then hides the card 1 s later. A newer
dictation replaces the card. History still records the dictation, marked not pasted.
