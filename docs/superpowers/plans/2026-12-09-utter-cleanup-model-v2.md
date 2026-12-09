# Cleanup model v2

**Goal (Kevin, 2026-12-09):** v2 formats messy real-world dictations as reliably as v1 formats tidy ones,
and never edits more than v1 does.

**Ship gates (v2 must meet all, else v1 stays):**
- Frozen exam (204, all unchanged): >= 203/204.
- Leaves correct text alone (held-out "same"): >= v1 (98%).
- New fixed messy "should format" set: clearly more right than v1 (not a 1-2 item difference).
- Held-back real misses (never used to design data): reported, v1 vs v2.

## Tasks

1. **Versioned model file name** (done, d831edb): `utter-cleanup-v1-q4_k_m.gguf`; older
   `utter-cleanup-*.gguf` files are removed after a download. Startup only compares sizes, and v1/v2
   can have the same size.
2. **Messy-input noise** (`training/asr_noise.py`, used by `build_dataset.py`): a noisy copy of some
   pairs. Edits: noisy input -> the same clean target. Unchanged examples: noisy input -> the same
   noisy text (so the model doesn't learn to repair punctuation in general). Noise: a comma after the
   word that introduces a quote/option list, some dropped commas, an extra pause comma.
3. **Real Parakeet transcripts** (`src-tauri/examples/transcribe_batch.rs`, `training/tts_asr.py`):
   Windows voices read dictated inputs aloud, Parakeet transcribes them; a pair is kept only if the
   words still match (guard). Train-split topics feed training; test-split topics become the messy
   test set. The audio is temporary and never kept.
4. **Targeted data for v1's misses**: more "mark as", "change ... to", "search for", "the command is"
   quotes; "or actually make it" corrections; plain inline lists that stay unquoted.
5. **Evaluation**: `evaluate.py` gains the messy set and the real-miss set (`training/real_misses.py`,
   evaluation only), and prints v1 and v2 side by side.
6. **Train** from base Qwen3-0.6B, same recipe; convert and quantize.
7. **Ship**: `MODEL_FILE` -> `utter-cleanup-v2-q4_k_m.gguf`, new SHA-256 and size, release tag
   `cleanup-model-v2`. Merge only with Kevin's OK.

## Outcome (2026-12-09)

Round 1 failed the frozen exam (199/204): it learned to tidy punctuation and to quote numbers and
function names. Round 2 limited edit noise to where formatting happens and halved the targeted quotes.

| | v1 | v2 (round 2) |
|---|---|---|
| Held-out (800) | 731 | 781 |
| Messy Parakeet transcripts (660) | 583 | 625 |
| Hand-written (89) | 79 | 86 |
| Leaves correct text alone (held-out) | 93% | 98% |
| Frozen exam (204) | 203 | 201 |

v2 missed the exam gate by 2 (a casing change and two wrong quotes in long run-ons) but over-edits
less overall; Kevin approved shipping v2. SHA-256 0d6c9e0b..., 396,704,608 bytes (same size as v1).
