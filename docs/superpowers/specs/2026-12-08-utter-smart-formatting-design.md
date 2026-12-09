# Smart formatting (optional cleanup model) — design

## Intent

The speech model already writes punctuation, capitals and contractions. Smart formatting adds what
it can't: quotes around words talked about as words, direct-speech quotes, numbered lists from
spoken enumerations, and resolved self-corrections ("2, actually 3" -> "3"). It uses Utter's own
small fine-tuned model (Qwen3-0.6B, "cleanup model v1", 397 MB, trained 2026-12-08 on the
`model-training` branch), runs on the CPU, and is optional: off by default, downloaded on request.
Kevin wants it easy to get: the model is published as a GitHub Release asset.

## Decided with Kevin

- **Quote rule A:** quote only words talked about as words (`Type "yes"`, `set it to "done"`,
  options/values lists); never names of buttons, keys, functions, fields.
- **Implied quotations without cues, and anything needing a big AI model, are out of scope.**
- **Distribution:** a GitHub Release (e.g. tag `cleanup-model-v1`) holds the GGUF file, its SHA-256
  and Qwen's Apache-2.0 licence/attribution. Not committed to the repo. Utter's download button
  fetches it from the release; people can also download it by hand. The repo is private until the
  video ships, so in-app download only works for others after it goes public; Kevin approves the
  release (push/publish) separately.
- **Runtime, approach A (chosen):** ship llama.cpp's `llama-server` (CPU build, ~25 MB) inside the
  installer as a sidecar; Utter starts it only while smart formatting is on and talks to it over
  localhost.
- **Off by default**, consistent with "AI cleanup off by default" and the zero-friction install.

## Approaches considered (runtime)

| | Approach | Trade-off |
|---|---|---|
| **A (chosen)** | Bundle `llama-server.exe` as a Tauri sidecar; HTTP on 127.0.0.1 | Proven in testing; isolated (a crash can't take Utter down); +~25 MB installer, one extra process while on |
| B | Link llama.cpp into Utter (e.g. `llama-cpp-2`) | One process, but the speech library (transcribe-cpp) vendors its own ggml; two copies clash at link time unless rebuilt from one shared ggml: fragile |
| C | Download the server binary with the model | Smallest installer, but downloads and runs an executable (antivirus flags, second failure point) |

## Behaviour

1. **Settings > Formatting:** "Smart formatting" switch (off), one-line explanation with an example,
   model status: *Not downloaded (397 MB)* with **Download**, a progress bar, *Ready*, or an error
   with **Retry**; a **Remove** link deletes the model file.
2. **Download:** from the release URL to `%LOCALAPPDATA%\Utter\models\cleanup\` (temp file, then
   rename); SHA-256 must match the value pinned in Utter, else the file is deleted and an error
   shown. Resumable is a nice-to-have, not required. For development, `UTTER_CLEANUP_MODEL` points
   at a local file (the release is private until launch).
3. **Server lifecycle:** started when the switch is on and the model is present (and at app start in
   that case); bound to 127.0.0.1 on a free port; health-checked; stopped when the switch goes off,
   the model is removed, or Utter exits. Settings mirror the tested run: `--jinja`, thinking off,
   temperature 0, context 2048, one slot. Kept warm while on (~600 MB RAM, stated in Settings).
4. **Per dictation:** after transcription, before paste, when on and ready: send the fixed system
   prompt from training plus the transcript. Paste the model's output **only if** it passes the
   safety check (below) and arrived within a time limit; otherwise paste the transcript unchanged.
   Skip the model for empty text and very long dictations (beyond what it was trained on).
5. **Safety check (Rust port of `training/guard.py`):** the model may only add punctuation, quotes,
   capitals and list layout; it may drop words only for list cues ("item one is", "first", ...) or
   after a self-correction cue ("actually", "no", "I mean", "sorry", "wait", "or rather", "scratch
   that", "make it", "make that"), at most 8 words. Unit tests mirror the Python checks.
6. **History** stores the text that was pasted. The listening pill already shows "working" during
   this step. The correction watcher watches the pasted (formatted) text.
7. **Logs:** status and counts only ("formatting: applied / unchanged / rejected / timed out / off,
   N ms"), never text.

## Goals

- Kevin's example: `It contains is, is not, contains, and starts with.` pastes as
  `It contains "is", "is not", "contains", and "starts with".`
- Correct text is left alone (the model scored 98% held-out, 203/204 on the frozen exam).
- Added latency on a typical CPU stays small; Utter never waits long or pastes something worse
  than the plain transcript.

## Non-goals

GPU inference; other models or model choice; per-app formatting styles; publishing the release now;
formatting in Retry (history re-transcription) in this version.

## Anti-goals

- Any reworded, added or lost words reaching the paste.
- Dictation blocked or noticeably slowed by the model (hangs, slow first use, server crash).
- Network calls other than the explicit model download; text leaving the PC.
- A broken or tampered download being used.

## Licences

Qwen3-0.6B: Apache-2.0 (licence + attribution in the release and the app's credits).
llama.cpp: MIT (notice in the app's credits). Training data was generated by Qwen3-8B (Apache-2.0)
and rules; no proprietary-model output.

## Answers and calls after the builder check (2026-12-08)

- **Release address (Kevin):** the GitHub repo doesn't exist yet. The release URL is a single
  constant (owner/repo/tag/asset) marked as a placeholder; until it's filled in, the Download
  button explains the model isn't published yet, and development uses `UTTER_CLEANUP_MODEL`.
- **Which file is v1 (call):** `training/out/utter-cleanup-q4_k_m.gguf` from round 4 (396,704,608
  bytes), the one that scored 203/204; its SHA-256 is pinned in the app.
- **Stricter safety check (call):** the Rust check is stricter than `guard.py` in two places, and
  `guard.py` is updated to match so the evaluation stays honest: list-cue words may be dropped only
  when the output is a list (has list lines); a self-correction may only remove a contiguous run of
  words that ends at or just before the correction cue, plus the cue itself. Punctuation and
  capitals may change (lists legitimately drop commas). The evaluation is re-run with the stricter
  check before shipping.
- **Terminals (call):** smart formatting is skipped for terminal and IDE-terminal targets (the apps
  `paste/combo.rs` already treats specially), so a numbered list can never be pasted as commands.
  Everywhere else it behaves the same.
- **llama.cpp build (call):** pin the tested release, b12655 Windows CPU x64. It ships as
  `llama-server.exe` plus DLLs, so they're bundled as Tauri resources (with the exe as the sidecar)
  rather than a single `externalBin`. Flags as tested (`--jinja`, `--chat-template-kwargs
  {"enable_thinking":false}`, `--temp 0`, `-c 2048`, `-np 1`).
- **Credits (call):** the README gains Qwen3 (Apache-2.0) and llama.cpp (MIT) credits, and Settings >
  Formatting shows a one-line "Uses Qwen3-0.6B (Apache-2.0) and llama.cpp (MIT)" note with the
  licence text shipped alongside. A full About page is out of scope.

## Left to the builder

Exact time limit and length cut-off (measure on a slower CPU profile; start around 1.5 s and the
training length), port/health-check details, how the sidecar is located in dev vs installed builds,
download progress events, UI copy beyond the strings above, where the Rust guard lives.
