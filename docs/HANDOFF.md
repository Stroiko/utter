# Utter: build handoff

Written 2026-12-07 in Kevin's YouTube research project (`N:\agentWorkspaces\personal\yt`), then handed to
this repo. This doc and `docs/research/` are the whole brief. Read all of it before planning.

## What Utter is

A free, open-source voice-dictation app for Windows: hold a hotkey, speak, release, and clean,
punctuated text is pasted wherever the cursor is, in any app. It is a local alternative to Wispr Flow
($15/month, cloud-only).

**It is not a SaaS.** People download an installer `.exe` and run it. There are no accounts, servers,
plans, telemetry or sync. Everything stays on the user's PC unless they choose to add their own API key.

## Why it exists (the video)

Kevin runs the YouTube channel @StroikoAi (building with Claude Code). Utter gets built for a video,
working title **"I Cancelled Wispr Flow and Built My Own with Claude Code (Free)"**, plus LinkedIn posts
about the build. The demand research is in `N:\agentWorkspaces\personal\yt\memos\2026-12-07-open-source-build.md`.

- Kevin is a real Wispr Flow Pro user: 300.5K words dictated, 177 wpm, a 30-day streak. That's the hook.
- The existing "built my own Wispr Flow" videos (Pat Simmons 97K views, Albert Olgaard 34K) are Mac-first
  and only do plain transcription. They have no AI cleanup, self-correction, per-app tone or voice editing.
- **Utter's angle:** a Windows-first build with Wispr's AI layer, running locally, free. The video ends
  with a side-by-side test against Wispr Flow on the same paragraph, measuring accuracy, latency and
  idle RAM.

So the build itself is content. Keep the architecture explainable on camera, and record notable
moments (first working dictation, first paste, first cleanup) as they happen.

## Decisions already made (don't reopen without Kevin)

| Area | Decision | Source |
|---|---|---|
| Platform | Windows 10/11 x64 first. Mac/Linux later, if ever | Kevin |
| Speech model | **NVIDIA Parakeet TDT 0.6B v2** (English), int8 for CPU. CC-BY-4.0: **credit NVIDIA in the About screen and README** | `docs/research/speech-to-text-models.md` |
| Do NOT use | parakeet-tdt-1.1b, canary-1b and any `-nc` model: they are non-commercial | same |
| Streaming | Not needed. Transcribe on key release. Expect ~0.5 s for a 10 s clip on CPU | same, §5 |
| App shell | Tauri (Rust backend + web UI). Speech through a Rust runtime: `transcribe-rs` / `transcribe.cpp` (what the open-source Handy app uses) or sherpa-onnx | same, §2 |
| Layout | Modeled on Wispr Flow's desktop app (described below) but with **our own name, logo, colors and wording**. Nothing that looks like Wispr's branding | Kevin |
| Model delivery | Don't bundle the ~730 MB model in the installer. Download on first run with a progress bar, from the official Hugging Face repo | recommendation |

## Layout (from Kevin's screenshot of Wispr Flow for Windows)

Dark theme, three columns:

- **Left sidebar:** app name at the top. Nav: Home, Dictionary, Snippets, Style, Settings (and later
  Transforms, Scratchpad). Help at the bottom.
- **Center (Home):** "Welcome back" header, then **Today's dictations**: a scrolling list with the
  time on the left and the dictated text on the right. Hover actions on each row: copy, re-paste, more
  (delete). A search icon above the list. A small "Powered by Parakeet" label.
- **Right panel (Home):** stats cards for **total words, words per minute, day streak**.
- **Floating mini bar** (not shown in the screenshot): a small pill at the bottom of the screen while
  dictating, with live mic-level bars, a processing state, and Esc to cancel.
- **Tray icon** with open/quit and start-with-Windows.

Wispr items deliberately left out because they only exist to sell subscriptions or are separate products:
Notetaker, Insights page, Voice Profile reports, Invite team, free-month promo, MCP setup, Pro badge.

## Features

### v1 (the video build)
1. **Hold-to-talk global hotkey**, default Ctrl+Win (Wispr's Windows default, so switchers feel at home),
   plus hands-free toggle (Ctrl+Win+Space). Esc cancels. Configurable.
2. **Paste at the cursor** through the clipboard, restoring the user's clipboard afterwards. Shift+Insert
   fallback for terminals/VS Code. "Paste last transcript" hotkey (Wispr uses Shift+Alt+Z).
3. **Local transcription** with Parakeet (above), CPU by default, GPU if available.
4. **Cleanup** with two layers:
   - Always on, no key needed: Parakeet's own punctuation/casing plus rule-based filler removal
     ("um", "uh", "you know"). Utter must work fully free out of the box.
   - Optional AI cleanup (off / light / medium): self-correction ("2, actually 3" → "3"), lists,
     formatting. Two backends: **local** via Ollama (Gemma 4 E4B or Qwen3.5 4B, thinking off) or the
     user's own **Claude Haiku** key. Research numbers: ~0.5–0.7 s added.
5. **Home**: today's dictations (stored locally, e.g. SQLite) plus stats (total words, wpm, streak).
6. **Dictionary**: words Parakeet gets wrong ("Claude", product names). Fixed after transcription and
   passed to the AI cleanup prompt.
7. **Snippets**: a spoken trigger ("my email") expands to saved text.
8. **Style**: tone per app (casual / neutral / formal), chosen by the foreground process name (Slack →
   casual, Outlook → formal). Only applies when AI cleanup is on.
9. **Settings**: hotkeys, microphone, cleanup level and backend, API key (stored with Windows Credential
   Manager, not plain text), start with Windows, sounds on/off.
10. **Installer**: a Tauri-built setup `.exe` (NSIS only: an MSI uninstall would leave the Start with Windows entry behind). Small idle RAM: measure it, because it goes in the video.

### v2 (after the video ships)
- **Command Mode**: select text, hold a hotkey, say "make this shorter". It's paid-only in Wispr, so it's
  a strong follow-up video.
- **Transforms**: saved prompts bound to hotkeys (e.g. "turn this ramble into a Claude Code prompt").
- **Scratchpad**: a notes area you dictate into.
- **Optional audio saving** so old dictations can be replayed and re-transcribed.
- Multilingual (Parakeet TDT 0.6B v3, 25 languages), cloud transcription with your own key (Groq / OpenAI),
  app context from nearby text (opt-in).

## Things to check early (unknown as of handoff)

- Does Kevin's PC have an NVIDIA GPU? This changes the default engine and the latency claims.
- Real end-to-end latency on Kevin's PC. Every GPU and LLM timing in the research is an estimate or
  comes from a Mac. Measure before saying any number on camera.
- Paste reliability in Kevin's real apps: Claude Code terminal, VS Code, browser, Slack, Outlook.
- Whether `transcribe-rs`/`transcribe.cpp` or sherpa-onnx is easier to package for Parakeet on Windows.
- Ctrl+Win as a hold hotkey on Windows: can it be captured without the Start menu firing?

## Constraints

- Open source. Pick a license with Kevin (MIT is the default choice). Credit NVIDIA (CC-BY-4.0).
- Don't reuse code, names, icons or wording from Wispr Flow. Handy is MIT, so its code may be studied and
  credited, but its name and logo are not open.
- Never record or publish Kevin's real dictation history: his Wispr history contains work data. Use
  sample dictations for the video and screenshots.
- No telemetry. No network calls except the model download and the user's own optional API keys.
- Never publish to LinkedIn or anywhere else without Kevin's explicit OK on the exact post. LinkedIn
  tooling lives in the yt repo (`linkedin/`, `.claude/skills/linkedin-post`).

## Suggested first steps for this thread

1. Read this file and both research files.
2. Confirm the open questions above with Kevin (GPU, license).
3. Write an implementation plan: milestones that each end in something demoable. Suggested order:
   hotkey + record + transcribe + paste (the "first dictation" moment) → mini bar → cleanup → Home
   history/stats → dictionary/snippets/style → settings → installer.
4. Build milestone 1 and get Kevin dictating with it as early as possible.
