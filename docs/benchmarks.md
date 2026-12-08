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

Not measured yet (M1 Task 6).

## Paste matrix

Not tested yet (M1 Task 6).
