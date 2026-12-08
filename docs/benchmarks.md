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

## Paste matrix

Not tested yet (M1 Task 6).
