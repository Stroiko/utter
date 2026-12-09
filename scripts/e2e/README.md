# Snippets end-to-end check

`snippets.mjs` drives the real, built Utter the way a person would. It starts its own copy of the
app in test mode, uses the Snippets page through the app's WebView2, and (in the full run) dictates
spoken clips into a real Edge page and reads back what was pasted. It is run by hand, not by
`cargo test`.

## Build first

```
pnpm install
pnpm tauri build --debug --no-bundle
```

This writes `src-tauri/target/debug/utter.exe` with the pages built in. A plain cargo exe won't
do: it loads the Vite dev server instead, and the check fails with "no page in the app shows the
sidebar". `cargo build` and `cargo test` both rewrite that same exe, so build with the command above
after them, right before the check. `cargo` and `cmake` must be on `PATH` (cmake comes with the
Visual Studio Build Tools).

## Two ways to run it

```
pnpm e2e:snippets:ui    # the Snippets page only
pnpm e2e:snippets       # everything
```

**`pnpm e2e:snippets:ui`** (`--ui-only`) presses no keys, opens no Edge window and never touches
the clipboard, so it can run while you work. You'll see the test copy of Utter open for a few
seconds. It adds `my email` and a formatted `my email signature` (bold, a bulleted list, a link)
through the page, checks a duplicate is refused, reopens the formatted one to check its formatting
came back, edits one, deletes one (Cancel first, then "Yes, delete it"), checks Home is empty
(the test copy has its own database, not your history) and takes screenshots.

**`pnpm e2e:snippets`** does all of that and also dictates. It **takes over the keyboard and focus
for about a minute**: don't type, click or dictate until it says it's done. It opens Edge on
`targets.html` and, for each clip, puts the Edge window in front, holds Ctrl+Win with `SendInput`,
and reads back what Utter pasted into a plain `<textarea>` and a formatted `contenteditable` box.
Before every key press it checks the Edge test window really is the foreground window; if it isn't
(and one attempt to bring it forward fails), the run stops without pressing anything rather than
paste into a window you're using. That check happens at key-down, not again while the keys are
held or when the text is pasted. The paste itself is covered by Utter: if focus has moved away from
the window that was in front at key-down, it leaves the text on the clipboard instead of pasting.
So **don't touch the PC until the run has finished**. If a paste doesn't arrive within 20 s, the
run records the failure, presses nothing more and goes straight to shutting down (a late paste could
otherwise land in the next box). Afterwards it checks the Home page: one history row per
dictation, the snippet tag on the rows where a snippet fired, and that Total words counts what was
said, not what was pasted. **It overwrites the clipboard**: Utter puts back text it found there,
but anything else (an image, copied files) is lost.

Options go after either command (`pnpm e2e:snippets --word`) or straight to
`node scripts/e2e/snippets.mjs`:

- `--port <n>`: the WebView2 remote-debugging port (default 9333). The script refuses to start if
  something already answers there.
- `--shots <dir>`: where screenshots go (default `%TEMP%\utter-e2e-shots`).
- `--word`: also dictate into a new Word document and read back the bold, the list, the link and
  the font the paste arrived in (design call 10). Off by default: it hasn't been run yet. Without
  Word it prints `Word not installed: skipped`.

It prints one `PASS` / `FAIL` line per check with what it read back, and exits 1 on any failure.

## Your installed Utter

It can stay open. The script warns when another `utter.exe` is running and leaves it alone. The
test copy is separate: its own database (`UTTER_DATA_DIR`), its own WebView2 profile
(`WEBVIEW2_USER_DATA_FOLDER`), both in a temp folder that's deleted at the end, and the script
stops only the process it started, by its PID. Your installed Utter ignores the scripted key
presses, but it still hears your real Ctrl+Win, so **don't dictate during the run**.

The test copy reads its audio from `current.wav` in the temp folder instead of the mic
(`UTTER_TEST_AUDIO`), and only while a scripted dictation is in progress does that file exist. A
real Ctrl+Win at any other moment gives it nothing to paste.

## Files

- `snippets.mjs`: the check (Playwright, `playwright-core` only, with the system's Edge).
- `make-audio.ps1 -OutDir <dir>`: makes the spoken clips offline with Windows text-to-speech
  (16 kHz mono 16-bit): `alone`, `mid`, `short`, `none`. If the speech model ever mishears one,
  reword the clip; don't loosen the check.
- `hold-hotkey.ps1 [-Keys Ctrl+Win] [-Milliseconds 900] [-ExpectTitle <text> [-ProcessId <pid>]]`: holds a shortcut with `SendInput`.
  Exits 3 without pressing anything when `-ExpectTitle` isn't in the foreground window's title.
- `targets.html`: the paste targets.
- `word-paste.ps1`: the Word part (`--word`).

# Shortcuts end-to-end check

`shortcuts.mjs` checks the keyboard shortcuts on the same built app (build it as above):

```
pnpm e2e:shortcuts
```

It **takes over the keyboard and focus for about a minute** and **overwrites the clipboard**, like
the full Snippets run: don't touch the PC until it has finished. It opens Edge on `targets.html`
and Utter's Settings, then:

- holds Ctrl+Win and reads back the dictation;
- starts hands-free with Ctrl+Win+Space, checks it keeps listening with no key held, and ends it
  with the same keys;
- records Ctrl+Alt as push to talk in the Shortcuts dialog (with Utter's own window in front),
  dictates with it, and checks the old Ctrl+Win does nothing;
- checks a shortcut already in use is refused with a reason, and that Esc cancels a recording;
- presses Alt+Shift+Z and checks the last dictation is pasted again, with a snippet's formatting,
  and that no "Z" is typed;
- presses Reset and dictates with Ctrl+Win again.

Options: `--shots <dir>` (save pictures of the Shortcuts dialog there), `--port <n>` (default
9334) and `--exe <path>` (a built `utter.exe` somewhere else, e.g. under another
`CARGO_TARGET_DIR`).

If a run fails with "nothing arrived" and the app log says `focus moved to another window
(SomeApp.exe)`, that program came to the front while the keys were held (often you, using the PC).
Run it again without touching anything.

## How the scripted keys work

`hold-hotkey.ps1 -Keys "Alt+Shift+Z"` presses those keys (Ctrl, Win, Alt, Shift, Space, Esc, F1 to F24, letters and digits). It marks each key press as a test
script's (a tag in the key event's extra info). An Utter started in test mode (`UTTER_TEST_AUDIO`
set) reacts to tagged key presses only; a normal Utter ignores every scripted key press, tagged or
not. With `-ProcessId`, the window to put in front is matched by process as well as title: Utter's
listening pill and copy card are also titled "Utter".
