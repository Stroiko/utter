# Word boosting (hotwords) for Parakeet TDT in Utter

Researched 2026-12-07 against source code at these commits: sherpa-onnx `27a3a9b` (main, after v2.0.3), transcribe.cpp `fcdf11c` (v0.6.0), NeMo `c9b3e90` (main), transcribe-rs 0.3.12 (crates.io). Claims carry a source link. **[unverified]** = could not confirm from a primary source. **[measured]** = run locally on this machine (AMD Ryzen 7 7800X3D, CPU only).

Goal: have the speech model itself prefer words from the user's dictionary at decode time (e.g. "Medusa" instead of "reducibility"). No fine-tuning and no LLM pass.

---

## TL;DR recommendation

**Add greedy-decode phrase boosting to Utter's own Parakeet decode loop, using the "single-hypothesis greedy reduction" that NeMo and transcribe.cpp use. Keep a post-ASR fuzzy match only as an optional, conservative fallback.**

How it works: on each greedy step the model's own argmax decides blank vs. token. Only when it emits a non-blank token are the non-blank logits re-ranked, adding a bonus to tokens that extend a dictionary term already in progress. The terms live in an Aho-Corasick automaton over token ids (or token text), with failure links. An unfinished match gives its bonus back. This is what NeMo does in `tdt_label_looping.py` and what transcribe.cpp merged in PR #221.

Why this one:
- **No latency cost.** It adds no beam and no extra ONNX calls, only a bonus added to the logit vector Utter already computes. transcribe.cpp measured +0.5% p50 latency ([PR #221](https://github.com/handy-computer/transcribe.cpp/pull/221)).
- **Safe.** Biasing changes *which* word is written, never *whether* one is written, so it cannot invent words on silence. transcribe.cpp measured +0.047 pp WER on FLEURS with 60 terms (same PR).
- **Changes at runtime.** The automaton is rebuilt from the word list on every dictation. That takes microseconds and needs no model rebuild.
- **Fits the current stack.** Utter already runs transcribe-rs over the istupakov ONNX export. The decode loop is ~50 lines of MIT code (`decode_sequence` in transcribe-rs `src/onnx/parakeet/mod.rs`). Utter can vendor it the same way it already vendors `ort-sys`.
- **Size of work:** about 300 to 500 lines of Rust plus tests, roughly 2 to 4 days **[estimate]**. The hard part is tokenizing terms the way the model writes them (see Q3).

Viable alternatives, in order:
1. **Switch the runtime to transcribe.cpp** (`transcribe-cpp` crate 0.6.0, MIT). It already has exactly this feature for Parakeet TDT, passed per run as `vocabulary`. It's the lowest-effort route if Utter is willing to move from ONNX Runtime to ggml/GGUF. Handy, the reference Tauri dictation app, already made that move.
2. **sherpa-onnx** (v2.0.2 or later) `modified_beam_search` plus hotwords. It works for Parakeet TDT and the hotwords can be set per stream. My local test fixed "Tauri" and "Siobhan" at about +25 ms per clip. Downsides: it needs a different ONNX export, beam search on TDT had a sentence-dropping bug until v2.0.2, and a second ONNX Runtime would conflict with the one `ort` already links.

---

## 1. sherpa-onnx hotwords with NeMo TDT

**Supported, but only recently, and only with `modified_beam_search`.**

- `modified_beam_search` and hotwords for NeMo transducers (TDT included) arrived in PR #3077, merged 2026-02-05, first released in v1.12.24 ([PR #3077](https://github.com/k2-fsa/sherpa-onnx/pull/3077)). The NeMo recognizer builds `OfflineTransducerModifiedBeamSearchNeMoDecoder` with `model_->IsTDT()` and a `ContextGraph` only when `decoding_method == "modified_beam_search"`. Greedy search ignores hotwords ([offline-recognizer-transducer-nemo-impl.h L51-L75](https://github.com/k2-fsa/sherpa-onnx/blob/master/sherpa-onnx/csrc/offline-recognizer-transducer-nemo-impl.h)).
- **Bug history matters.** Issue #3267 reported that `modified_beam_search` with Parakeet TDT v3 on Windows returned empty or hallucinated text about 20% of the time ([#3267](https://github.com/k2-fsa/sherpa-onnx/issues/3267)). PR #4084 (in v2.0.2, 2026-11-19) rewrote the TDT beam search with per-frame buckets and NeMo-style (token, duration) candidates. It also fixed a hotword boost that was double-counted and never taken back. It added a per-stream `length_reward` option, set with `stream.set_option("length_reward","0.5")`, which "works well for parakeet-tdt-0.6b-v3 and v2" ([PR #4084](https://github.com/k2-fsa/sherpa-onnx/pull/4084)). Use v2.0.2 or later.
- **Hotwords can change per stream at runtime.** `CreateStream(const std::string &hotwords)` encodes the per-call hotwords, merges them with the file's, and builds a fresh `ContextGraph` per stream ([impl.h L119-L153](https://github.com/k2-fsa/sherpa-onnx/blob/master/sherpa-onnx/csrc/offline-recognizer-transducer-nemo-impl.h)). The C API is `SherpaOnnxCreateOfflineStreamWithHotwords`. Phrases are separated by `/` or newline. A phrase may end with `:score` for its own boost ([utils.cc `EncodeHotwords`](https://github.com/k2-fsa/sherpa-onnx/blob/master/sherpa-onnx/csrc/utils.cc)).
- **Tokenization is the catch.** With `modeling_unit=bpe` the hotwords are split by `ssentencepiece` using a `bpe.vocab` file (piece + score). NeMo exports ship only `tokens.txt`, which has no scores. sherpa provides `scripts/nemo/generate_bpe_vocab.py` to produce `bpe.vocab` from the `.nemo` tokenizer, which needs Python but only once at dev time ([script](https://github.com/k2-fsa/sherpa-onnx/blob/master/scripts/nemo/generate_bpe_vocab.py)). The other route came in v2.0.2 (PR #4088): give a phrase already tokenized as pieces from `tokens.txt` (e.g. `▁Het zn er`). PR #4088 explains why. A vocab rebuilt from `tokens.txt` split `Hetzner` as `▁H et zn er`, but the model emits `▁Het zn er`. On one list of 349 names, 253 split differently from the model, and "a hotword whose tokens the model never emits can never match" ([PR #4088](https://github.com/k2-fsa/sherpa-onnx/pull/4088)).
- **Published models.** `sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8` (GitHub release `asr-models`, 482 MB tar.bz2; also [HF](https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8)) contains `encoder.int8.onnx` (652 MB), `decoder.int8.onnx`, `joiner.int8.onnx` and `tokens.txt`, with **no `bpe.vocab`** (checked HF file list 2026-12-07). It is a **different export** from istupakov's (`encoder-model.int8.onnx`, `decoder_joint-model.int8.onnx`, `nemo128.onnx`, `vocab.txt`) ([HF](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v2-onnx)). Switching to sherpa means a second ~650 MB model download, or replacing the current one.
- Side note from PR #4084: on long clips with pauses, **greedy** decoding with the *v3* int8 export dropped whole sentences (17.2% WER against 4.7% for v2-int8). The cause was traced to the int8 encoder. v2-int8 was fine ([PR #4084](https://github.com/k2-fsa/sherpa-onnx/pull/4084)). That's another reason for Utter to stay on v2.

**Local test [measured].** sherpa-onnx v2.0.3 Windows x64 prebuilt (`shared-MT-Release-no-tts`), the v2-int8 model above, 4 threads. Input was four Windows SAPI TTS clips, 3.5 to 5 s each (17.7 s total). TTS audio is cleaner than real dictation, so treat the accuracy results as anecdotal.

| Decoding | Elapsed, 4 clips | Output (changed words) |
|---|---|---|
| greedy | 0.80 / 0.82 s | "Kabirnets and **Torai**", "**Siobin** and Nehemite" |
| modified_beam_search (4 paths) | 0.92 / 0.92 s | "Kabirnets and Tori", "Syabin and Nehemite" |
| MBS + hotwords (score 1.5, greedy longest-match tokens) | 0.93 / 0.99 s | "Kabirnets and **Tauri**", "**Siobhan** and Nehemite" |
| MBS + hotwords (score 3.0, extra tokenization variants) | 0.69 s (3 clips) | "**Kubernetes** and Tauri", "Siobhan and **Niamhite**" |

Takeaways:
- Beam plus hotwords costs about **+25 to 45 ms per ~4.4 s clip** over greedy (+12 to 20%).
- "Kubernetes" was fixed only after I added the token sequence `▁K u b er n et es`. My longest-match split `▁K ub er ne te s` never matched, which confirms the tokenization pitfall above.
- "Niamhite" shows a boosted term glued onto a partial word.
- The control sentence and "Medusa" (already right) were unchanged.

## 2. Rust crates: `sherpa-onnx` and `sherpa-rs`

- **`sherpa-onnx` 2.0.3** (official, Apache-2.0, published 2026-11-22; [crates.io](https://crates.io/crates/sherpa-onnx)) exposes everything needed:
  - `OfflineRecognizerConfig { decoding_method, max_active_paths, hotwords_file, hotwords_score, .. }`
  - `model_config.modeling_unit` and `bpe_vocab`
  - `OfflineRecognizer::create_stream_with_hotwords(&str)`
  - `OfflineStream::set_option(key, value)`, which covers `length_reward`

  Source: [`sherpa-onnx/rust/sherpa-onnx/src/offline_asr.rs` L605-L681, L761-L769, L835](https://github.com/k2-fsa/sherpa-onnx/blob/master/sherpa-onnx/rust/sherpa-onnx/src/offline_asr.rs). Upstream has a Tauri example: `tauri-examples/non-streaming-speech-recognition-from-file`.
- **Linking on Windows.** `sherpa-onnx-sys/build.rs` downloads prebuilt archives from GitHub releases at build time (override with `SHERPA_ONNX_LIB_DIR` or `SHERPA_ONNX_ARCHIVE_DIR`).
  - **Static is the default**: `sherpa-onnx-v{ver}-win-x64-static-MT-Release-lib.tar.bz2`, linking `sherpa-onnx-c-api`, `sherpa-onnx-core`, kaldi/fst libs and a **static `onnxruntime`**.
  - With `shared`, it uses `...-shared-MT-Release-lib` and copies the DLLs (`onnxruntime.dll`, `sherpa-onnx-c-api.dll`, ...) next to the exe.

  Source: [build.rs L16-L30, L383-L417, L448-L466, L857](https://github.com/k2-fsa/sherpa-onnx/blob/master/sherpa-onnx/rust/sherpa-onnx-sys/build.rs). Note the static libs are built against the static CRT (`MT`).
- **Conflict risk for Utter [unverified, not tested].** Utter already links ONNX Runtime through `ort`/`ort-sys` (vendored, DirectML build). A second ONNX Runtime, statically linked by sherpa, will probably cause duplicate-symbol or CRT (`/MT` vs `/MD`) link errors. Shared mode would ship a second `onnxruntime.dll` that clashes by name. In practice, adopting sherpa means **replacing** transcribe-rs and `ort`, not adding to them.
- **`sherpa-rs` 0.6.8** (thewh1teagle, MIT) has `TransducerConfig { decoding_method, hotwords_file, hotwords_score, modeling_unit }`. However, it pins sherpa-onnx **v1.12.15** ([dist.json](https://github.com/thewh1teagle/sherpa-rs/blob/main/crates/sherpa-rs-sys/dist.json)), which predates NeMo beam search and hotwords (v1.12.24) and the TDT fix (v2.0.2). It also only calls `SherpaOnnxCreateOfflineStream`, so it has no per-stream hotwords ([transducer.rs](https://github.com/thewh1teagle/sherpa-rs/blob/main/crates/sherpa-rs/src/transducer.rs)). Not usable for this.

## 3. NeMo's own word boosting, and reimplementing it in Rust

- **What exists** ([NeMo word boosting docs](https://docs.nvidia.com/nemo/speech/latest/asr/asr_customization/word_boosting.html)):
  - **GPU-PB** (GPU phrase-boosting tree, shallow fusion) works for CTC, RNN-T/TDT (`greedy_batch` or `malsd_batch`) and AED.
  - **Per-stream boosting** is "currently supported for greedy label-looping decoding with Transducers (RNN-T, TDT)", with a `biasing_request` per utterance and a per-phrase `boosting_model_alpha`.
  - **CTC-WS** (CTC word spotter) needs a CTC head, which Parakeet TDT v2 doesn't have.
  - **Flashlight** boosting is CTC plus KenLM only.

  None of these is shipped as a C++ or ONNX artifact. They are PyTorch and CUDA.
- **Algorithm** (TurboBias / GPU-PB paper, [arXiv 2508.07014v2](https://arxiv.org/html/2508.07014v2)):
  - Prefix tree of tokenized phrases with Aho-Corasick failure links.
  - Arc weight `w(1)=c0`, `w(d)=c0·β+ln(d)` (defaults `c0=1`, `β=2`).
  - Failure arcs subtract the score already accumulated, so a partial match is undone.
  - Final nodes back off with zero cost.
  - Fused as `acoustic + λ·boost`.
  - Results for RNN-T greedy: phrase F-score 42.5→70.4 (CSTalks), about +8 to 10 points absolute on average, at a 2 to 5% RTFx cost on GPU.
- **Greedy integration in NeMo's source.** `tdt_label_looping.py` computes the unbiased `max` over token logits. It then adds the fusion scores to the non-blank logits. Finally it uses `torch.where(labels == blank, labels, fusion_labels_max)`, so **the blank/non-blank decision stays the model's own** and only the choice of non-blank token is biased ([tdt_label_looping.py L440-L467](https://github.com/NVIDIA/NeMo/blob/main/nemo/collections/asr/parts/submodules/transducer_decoding/tdt_label_looping.py)). The tree code is `context_biasing/boosting_graph_batched.py` (721 lines) and `context_graph_universal.py` (633 lines), most of which is GPU batching.
- **Reimplementing it on Utter's greedy loop is realistic.** transcribe-rs `decode_sequence` already does argmax over `vocab_logits` per step ([transcribe-rs 0.3.12 `src/onnx/parakeet/mod.rs` L328-L376](https://github.com/cjpais/transcribe-rs)). The change:
  1. If the argmax is not blank, add `bonus[token]` from the automaton state to the non-blank logits and re-take the argmax.
  2. Advance or fall back in the automaton.
  3. Clear unfinished matches at the end.

  The automaton is about 150 lines, and transcribe.cpp's `src/transcribe-phrase-boost.{h,cpp}` (MIT) is a direct reference. **[estimate: 2 to 4 days including tests]**
- **Tokenization options for Utter** (the hard part, see Q1):
  - (a) Ship the model's SentencePiece `tokenizer.model` (inside the `.nemo`, CC-BY-4.0) and encode with a Rust SentencePiece/BPE implementation **[crate choice unverified]**.
  - (b) Generate a `bpe.vocab` once with sherpa's script and implement BPE-by-score.
  - (c) **My own suggestion, not from a source:** match on token *text* instead of ids. Keep a character-level trie of dictionary words. At each emitting step, give the bonus to any top-k candidate whose text continues the current match. This makes the result independent of how the model splits a word, which is exactly where my sherpa test failed for "Kubernetes".
- **Surprise found while reading transcribe-rs.** Its Parakeet decoder **ignores TDT duration outputs**. It truncates the logits to `vocab_size` and always advances one frame on blank (`MAX_TOKENS_PER_STEP = 10`), so it decodes the TDT model as a plain RNN-T (same file, L349-L373). This runs the decoder on every encoder frame instead of skipping frames, and may differ slightly from NeMo's TDT greedy **[accuracy impact unverified]**. If Utter vendors this loop for biasing, it could add duration skipping at the same time.

## 4. Alternatives: transcribe.cpp, transcribe-rs, others

- **transcribe.cpp already has it (merged 2026-11-20, in v0.6.0).** PR #221, "parakeet: honor run_params.vocabulary with phrase boosting" ([PR](https://github.com/handy-computer/transcribe.cpp/pull/221)):
  - Covers the TDT and RNN-T greedy decoders.
  - Terms are tokenized with the model's own SentencePiece encoder from a word boundary, then built into an Aho-Corasick automaton over token ids.
  - The model's argmax decides blank vs. token. The vocabulary only re-ranks non-blank tokens.
  - **No bonus for a term's first piece.** Boosting first pieces "rewrote ordinary words".
  - An unfinished match gives its bonus back.
  - Empty list gives bit-exact output.

  Measured with Parakeet v3 Q8 (via the [OpenRamble report](https://github.com/mikwiseman/openramble/blob/47a2e6c7770b73c0a9a356e9c0ab7d3d9ee3642c/research/term-biasing-2026-10/REPORT.md)):
  - Held-out term recall 22/37 → 31/37.
  - FLEURS WER +0.047 pp.
  - 0 words written on silence or noise clips.
  - p50 latency +0.5%.
  - A rejected earlier design let the bonus outscore blank and wrote "Postgres." on 2 s of silence.

  Current docs give the default bonus as **3.0** (the PR said 8.0). Terms also match with the first letter's case flipped ([docs/prompting.md](https://github.com/handy-computer/transcribe.cpp/blob/main/docs/prompting.md)).
- **transcribe.cpp in Rust.** The `transcribe-cpp` crate 0.6.0 (MIT) passes `vocabulary` per run, so runtime dictionary changes are free ([session.rs](https://github.com/handy-computer/transcribe.cpp/blob/main/bindings/rust/transcribe-cpp/src/session.rs)).
  - The default link is static and self-contained. A first build needs a C++ toolchain and CMake, which affects developers only ([Rust README](https://github.com/handy-computer/transcribe.cpp/blob/main/bindings/rust/transcribe-cpp/README.md)).
  - The Parakeet TDT 0.6B v2 GGUF is Q8_0 730 MB with 1.69% WER on LibriSpeech test-clean ([model doc](https://github.com/handy-computer/transcribe.cpp/blob/main/docs/models/parakeet-tdt-0.6b-v2.md)).
  - CPU speed in that doc is 278 ms for an 11 s clip on an M4 Max and 696 ms on a Ryzen 7 4750U, so roughly 2x slower than ONNX int8 on comparable hardware **[comparison unverified, different machines]**.
  - Handy now runs every model through `transcribe-cpp` 0.6.0 ([Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml)).
- **transcribe-rs.** It has no hotword or biasing support, and no issues or PRs mention it (searched "hotword", "boost", "bias", "vocabulary", "beam" on [cjpais/transcribe-rs](https://github.com/cjpais/transcribe-rs), 2026-12-07). It is greedy only.
- **Other.** onnx-asr (istupakov) is Python **[biasing support not checked]**. NeMo itself is Python plus PyTorch, so it doesn't fit a one-click install.

## 5. Latency: beam plus biasing vs greedy on CPU

- **[measured]** sherpa-onnx v2.0.3, Parakeet v2 int8, 4 threads, 7800X3D:
  - Greedy: about 200 ms per 4.4 s clip (encoder-dominated).
  - `modified_beam_search` (4 paths), with or without 6 hotwords: about +25 to 45 ms per clip (table in Q1).
- sherpa PR #4084, CPU 4 threads: for a non-TDT NeMo transducer, MBS CPU time was 18.9 s vs 20.6 s for 138 s of audio (old vs new MBS). It gives no greedy baseline ([PR #4084](https://github.com/k2-fsa/sherpa-onnx/pull/4084)).
- Greedy plus boosting (NeMo and transcribe.cpp style): +0.5% p50 on Apple Metal ([transcribe.cpp PR #221](https://github.com/handy-computer/transcribe.cpp/pull/221)). On GPU, GPU-PB costs 2 to 5% RTFx ([arXiv 2508.07014](https://arxiv.org/html/2508.07014v2)). On CPU in Rust the cost should be a few µs per step on top of the existing ONNX decoder call **[estimate]**.

## 6. Fallback: post-ASR fuzzy or phonetic replacement

- **Crates:**
  - [`strsim`](https://crates.io/crates/strsim) 0.11.1 (MIT): Levenshtein, Jaro-Winkler, and others.
  - [`rphonetic`](https://docs.rs/rphonetic) 4.0.2 (Apache-2.0, MIT-compatible): `DoubleMetaphone`, `Metaphone`, `Soundex`, `Nysiis`, `BeiderMorse`, `MatchRatingApproach`.
  - [`triple_accel`](https://crates.io/crates/triple_accel) 0.4.0 (MIT): SIMD edit distance.
  - [`natural`](https://crates.io/crates/natural) 0.5.0 (MIT, last released 2020): Soundex.
- **Prior art.** Handy's "custom words" works this way:
  - It builds n-grams of the transcript and scores them against each custom word with `strsim::levenshtein`.
  - It multiplies the score by **0.3 when the Soundex codes match** (`natural::phonetics::soundex`) and accepts a match below a threshold (default 0.18).

  Source: [Handy `src-tauri/src/audio_toolkit/text.rs`](https://github.com/cjpais/Handy/blob/main/src-tauri/src/audio_toolkit/text.rs).
- **Known pitfall: false replacements.** Handy issue #2436: with custom words `Madero` and `Quanta`, French "me dire" became "Madero" and "quand tu" became "Quanta". Soundex ignores vowels and keeps only 4 characters, so `quandtu`, `quiont` and `quanta` all become `q530`. Over 1,500 correct dictations with 380 custom words this caused about **2,170 replacements (1,300+ on words of 4 letters or less), against 92 with the phonetic boost off**. The maintainer declined to change it ([#2436](https://github.com/cjpais/Handy/issues/2436)). Related reports: possessives ([#2600](https://github.com/cjpais/Handy/issues/2600)) and threshold tuning (#2179).
- **If Utter adds this fallback:**
  - Off by default, or limited to candidates of 5 letters or more.
  - Never replace a word that is in an English dictionary.
  - Compare whole n-grams against multi-word terms.
  - Use Double Metaphone (which keeps more consonant detail than Soundex) as a gate, not as a score multiplier.
  - Log every replacement so the user can see it.

  These are design suggestions drawn from the failure above, not a sourced recipe. In the "Medusa" → "reducibility" case, the post-pass would also need to match one word against a 5-syllable word, which edit distance handles poorly. That is another reason to bias inside the decoder.
