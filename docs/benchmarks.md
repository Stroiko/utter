# Utter benchmarks

Measured numbers only. Anything said on camera comes from this file.

## Hardware

Kevin's PC: AMD Ryzen 7 7800X3D (8 cores), 64 GB RAM, NVIDIA RTX 3080 Ti 12 GB, Windows 11 Pro.

## ASR only (Parakeet TDT 0.6B v2, int8 ONNX, transcribe-rs 0.3.12)

`cargo run --release --example bench_asr`: fixture `src-tauri/tests/fixtures/sample-en.wav`
(5.47 s, Windows TTS voice, clean audio). One warm-up, then the median of 10 runs.

| Date | Device | Model load | Median | Min / max | Speed |
|---|---|---|---|---|---|
| 2026-12-07 | CPU | 970 ms | **214 ms** | 197 / 305 ms | 26x real time |
| 2026-12-07 | DirectML (RTX 3080 Ti) | 2,231 ms | 222 ms | 205 / 254 ms | 25x real time |

Transcript (both devices): "Utter turns my voice into text on Windows, and it runs completely offline." (exact)

Takeaways:
- CPU is as fast as DirectML for this int8 model, so CPU stays the default for everyone.
- At ~26x real time, a 10 s dictation would take about 0.4 s of ASR on this CPU (extrapolated, not measured).
- The fixture is clean TTS audio. Real-microphone numbers come from the end-to-end runs below.

## Engine comparison: transcribe.cpp vs ONNX (M2a Task 1, 2026-12-07)

Fixtures: `sample-en.wav` (5.47 s) and `names-en.wav` (5.57 s, Windows TTS: "Deploy it with Kubernetes and
Tauri, then ask Siobhan to review the Medusa build."). Vocabulary = Kubernetes, Tauri, Siobhan, Medusa.
CPU only, median of 10 runs after a warm-up.

| Engine / model | Load | sample | names, no vocab | names, vocab | Peak RAM (whole bench) |
|---|---|---|---|---|---|
| ONNX int8 (transcribe-rs, M1) | 956 ms | 196–214 ms | "Torai", "Syaban" (2/4) | n/a | ~733 MB working set in app |
| transcribe.cpp Q8_0 (730 MB) | 190 ms | 264 ms | "Tori", "Syaban" (2/4) | **4/4**, 280 ms | 1,071 MB |
| transcribe.cpp **Q5_K_M (539 MB)** | 174 ms | **213 ms** | "Tori", "Siobin" (2/4) | **4/4**, 234 ms | 889 MB |

With the vocabulary, sample-en.wav is unchanged on both GGUF models (exact transcript).

### Dictionary size (Q5_K_M, `bench_asr`, release, median of 10)

| Dictionary | sample-en | names-en | names-en output |
|---|---|---|---|
| 0 words | 221 ms | 205 ms | "Tori", "Siobin" |
| 500 words (496 generated + the 4 names) | 222 ms | 205 ms | all 4 names right; sample unchanged |

### Known limitation: over-boosting similar words

transcribe.cpp 0.6.0 doesn't expose a boost strength. A dictionary word that starts like a spoken
word can bend it: with only "Udemy" in the dictionary, the fixture's "Utter" comes out "Udder"
("Udon" does the same). Pinned by the `known_over_boost_similar_word_prefix_bends_a_spoken_word`
test. Not yet seen with real voice; watch for it in M2a demos.

## Real-voice test set (`bench_real`)

`cargo run --release --example bench_real` re-transcribes the clips marked "Use for testing" on Home
(saved audio must be on), once with an empty dictionary and once with the current one, and scores
each against the text typed when marking. Word accuracy = 1 − (word edits ÷ reference words). Only
clip counts and accuracy go in this file; never transcripts.

| Date | Profile | Clips | Dictionary | No dictionary | With dictionary |
|---|---|---|---|---|---|
| 2026-12-08 | Demo (the two TTS fixtures, to check the tool) | 2 | 4 words | 92.6% | 100.0% |
| — | Kevin's voice | not yet marked | | | |

## Idle RAM in the app (`pnpm tauri dev`, 20 s after "ready", no dictation yet)

| Date | Engine | Startup to ready | Working set | Private |
|---|---|---|---|---|
| 2026-12-07 | ONNX int8 (M1) | ~1,000 ms | 733 MB | n/a |
| 2026-12-07 | transcribe.cpp Q5_K_M (M2a) | **189 ms** | **508 MB** | 330 MB |

Debug build of Utter's own code (dependencies optimized). Re-measure on the release installer before
quoting on camera.

## End-to-end (key release → text pasted)

`pnpm tauri dev` (dependencies built with opt-level 3), CPU, Kevin's real mic, pasting into Notepad.
"Release → done" includes the 250 ms clipboard-restore wait that runs after the paste is sent,
so text appears on screen about 250 ms earlier than that column.

| Date | Audio | ASR | Release → done | Text on screen (≈) |
|---|---|---|---|---|
| 2026-12-07 | 1.7 s | 74 ms | 437 ms | ~190 ms |
| 2026-12-07 | 3.9 s | 126 ms | 532 ms | ~280 ms |
| 2026-12-07 | 5.5 s | 187 ms | 666 ms | ~420 ms |

Accuracy note (first real test): everyday words came out right. A project name ("Medusa") was
misheard as "reducibility", which is the expected weakness on names and jargon (see Dictionary, M5).

Second real test (2026-12-08, transcribe.cpp Q5_K_M, **empty dictionary**): Kevin said "Medusa" and it
came out "Medusa". So the miss is not reliable on this engine. The M2a before/after demo needs a word
that this engine gets wrong repeatedly with an empty dictionary (check 3 tries before filming).

## Long dictations (2026-12-10)

`cargo run --example bench_long -- tests/fixtures/long-en.wav`: a 117.7 s clip (Windows TTS voice, clean
audio, 334 words; `scripts/make-fixtures.ps1`). Dev profile (dependencies at opt-level 3), AVX2 build,
CPU, median of 3. The PC was not idle (35–55% CPU from other work), so absolute times are on the high
side; both columns were measured in the same run.

**Before: the whole recording in one pass at key release.** The wait grows with the length (about
26x real time throughout):

| Audio | Wait after release |
|---|---|
| 5 s | 192 ms |
| 10 s | 356 ms |
| 30 s | 1,118 ms |
| 60 s | 2,510 ms |
| 90 s | 3,426 ms |
| 117.7 s | 4,537 ms |

**Now: in pieces while the key is held** (`pipeline::pieces`). Once 18 s is waiting, the part up to a
pause is transcribed in the background, with 3 s of audio on each side for context:

| | |
|---|---|
| Pieces done before release | 8 (647–798 ms each, while still recording) |
| Wait after release | **398 ms** |
| Worst case (key released just as a piece starts) | 1,195 ms |
| Words that differ from one pass, punctuation and capitals included | **0 of 334** |

Dictations under 18 s are transcribed in one pass at release, as before.

Accuracy on harder clips (`bench_long --quick`, each scored against the words that were spoken;
"wrong" = wrong words, "strict" = also counting punctuation and capitals). The harder clips are not
fixtures: an 82.9 s TTS clip with 700 ms pauses in the middle of sentences, and white noise mixed in.

| Clip | One pass (wrong / strict) | In pieces (wrong / strict) |
|---|---|---|
| long-en, clean | 4 / 4 | 4 / 4 |
| long-en, noise 15 dB below speech | 5 / 5 | 4 / 4 |
| mid-sentence pauses, clean | 2 / 12 | 1 / 6 |
| mid-sentence pauses, noise 15 dB below | 5 / 13 | 1 / 6 |
| mid-sentence pauses, noise 10 dB below | 5 / 14 | 1 / 9 |

Cutting without context is what goes wrong: each piece then reads as its own sentence ("…a fix for
that. But I want…" instead of "…for that, but I want…"; 7 of 334 words differed on long-en).

Not measured yet: a real voice on a real microphone, and a slower PC.

## Correction watcher coverage (M2c Task 1, 2026-12-08)

`examples/uia_probe.rs`: reads the focused field through UI Automation and prints only its type and
length plus whether a typed test phrase is present (never the text itself).

| App | Focused element | Pattern | Reads back the typed phrase |
|---|---|---|---|
| Notepad (Win 11) | Document | TextPattern | yes |
| Edge, `<textarea>` | Pane on the first query, Edit on the second | TextPattern | yes, from the **second** query (Chromium turns accessibility on when first asked) |
| T3 Code (Electron) | Edit | TextPattern | text read (len only); stand-in for Slack / VS Code, which use the same engine |
| Windows Terminal | Text (whole buffer, ~490 chars) | TextPattern | yes |
| Slack | not tested (typing into a real workspace risks sending a message) | | |
| VS Code, Chrome | not installed | | |
| Notepad++ (Scintilla editor) | not watched: the editor doesn't expose its text to UI Automation (safe; seen 2026-12-08) | | |
| Store (UWP) apps, e.g. Calculator, Settings | not watched: the window belongs to ApplicationFrameHost, the field to the app's own process, so the process check fails (safe) | | |

Prompt window: a Tauri window built with `focusable(false)`, `focused(false)`, always on top and no
decorations, shown while Notepad had focus. Notepad stayed in front and kept receiving keystrokes.

Automated check (Task 5, `corrections::uia` tests): the real UI Automation reader against an
off-screen edit box the test owns (no keystrokes, no other app). A retyped word is caught, a field
that doesn't contain the paste is never watched, and a password box is never read.

Only dictations up to 20 s are watched (`MAX_CHECK_SAMPLES`): the audio check shares the dictation
thread, so a hotkey press during it waits (under ~1 s on CPU).

Prompt seen working end to end in: _pending the hand check (Notepad, then Slack or a browser)._

## Paste matrix

Not tested yet (M1 Task 6).
