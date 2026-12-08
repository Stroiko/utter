# Speech-to-text for a Wispr Flow clone (Windows first)

Researched 2026-12-07. The field moves monthly, so every number carries its source and date. Anything without a primary source is marked **[unverified]** or **[estimate]**.

Use case: hold a hotkey, speak 5 to 30 seconds, release, and polished text is pasted at the cursor in any app.

---

## TL;DR recommendation

| Layer | Default | Why |
|---|---|---|
| Local ASR, NVIDIA GPU | **Parakeet TDT 0.6B v2** (English) or **Fluid Speech Pro / Parakeet TDT 0.6B v3** (25 languages) | Near the top of open models on accuracy, thousands of times faster than real time, ~0.6B params, punctuation and casing built in, CC-BY-4.0 (commercial OK with attribution) |
| Local ASR, CPU only | **Same Parakeet model, int8 ONNX or Q8_0 GGUF** | ~20x real time on a Ryzen 5700X CPU, so a 10 s clip takes about 0.5 s. Whisper large-v3-turbo on CPU is much slower |
| Runtime | **sherpa-onnx** or **transcribe-rs** (Rust, ONNX Runtime) inside **Tauri**; **transcribe.cpp** is the newer all-in-one option | Handy, the open-source dictation app, already ships this exact pattern (Tauri + Parakeet V3 + Whisper) |
| Cleanup LLM, local | **Gemma 4 E4B** or **Qwen3.5 4B (thinking off)** via Ollama/llama.cpp on GPU | A real dictation app measured a 488 ms median for the polish step with local Gemma 4 E4B |
| Cleanup LLM, cloud | **Claude Haiku 5.5** ($0.10/$0.50 per 1M tokens) or **Gemini 2.5 Flash Lite** (benchmarked 97/100 at 700 ms) | Cheap, and needed on CPU-only PCs where a 4B local model is too slow |
| Optional cloud mode | **AssemblyAI Dictation API** (ASR + cleanup in one call, "typical short clips under one second") or **gpt-transcribe** ($0.0045/min) / **Groq whisper-large-v3-turbo** ($0.04/hr) + Haiku | One call does what the whole local pipeline does; the split option is the cheapest |
| Streaming? | **No. Transcribe on key release.** | Parakeet finishes a 10 s clip in well under a second even on CPU. Streaming adds complexity and lowers accuracy |

---

## 1. Local / open-weight models

### Read this first: the leaderboard changed in 2026

The Hugging Face Open ASR Leaderboard swapped its English test sets around September 2026. It now averages AMI, Earnings22 (AA-cleaned), GigaSpeech, SPGISpeech, URGENT24 (noisy), Voice Arena Monsoon (Indian-accented conversation) and VoxPopuli, plus two private sets. WER is computed after stripping punctuation and casing and removing filler words. (Source: leaderboard methodology in `constants.py`, https://huggingface.co/spaces/hf-audio/open_asr_leaderboard/raw/main/constants.py)

- Numbers below are from the **07-12-2026 snapshot**, pulled through the leaderboard's Gradio API (https://hf-audio-open-asr-leaderboard.hf.space/gradio_api/info, endpoint `/_main_table_update`, version `latest` = `07-12-2026`).
- Moonshine, distil-whisper, Kyutai and Phi-4 are **not** in the current snapshot, so their numbers come from older snapshots (20-05-2026 = old dataset mix, 11-09-2026 = new mix). Numbers from different snapshots **cannot be compared directly**.
- **RTFx is measured on a datacenter GPU with batching.** It ranks throughput. It is not the latency you get for one 10-second clip on a home PC. Use it only to compare models with each other.
- **Punctuation is not scored**, so the leaderboard cannot tell you which models output clean, cased text. That column comes from the model cards.
- A new column, **VoiceCodeBench Entity Match** (higher is better), checks whether names, numbers, identifiers and commands come out right. That matters for dictation into IDEs and chat. It is not part of the average yet.

### Comparison table

WER = Open ASR English average (lower is better). Snapshot noted per row.

| Model | WER (snapshot) | RTFx | Entity match (VCB) | Size | Languages | License (commercial?) | Streaming | Punct + case | Source |
|---|---|---|---|---|---|---|---|---|---|
| **nvidia/parakeet-tdt-0.6b-v2** | 6.93 (07-12); 6.88 with the "fast-gpu-asr" runner | 5,754 (16,935 fast runner) | 85.7 | 0.6B, ~2.5 GB ckpt, Q8_0 GGUF 730 MB | English | CC-BY-4.0, yes | No (offline) | Yes | [card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2), [GGUF](https://raw.githubusercontent.com/handy-computer/transcribe.cpp/main/docs/models/parakeet.md) |
| **nvidia/parakeet-tdt-0.6b-v3** | 7.18 (07-12) | 5,920 | 78.8 | 0.6B, Q8_0 740 MB | 25 European, auto-detect | CC-BY-4.0, yes | NeMo chunked inference only | Yes | [card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) (released 2025-08-14) |
| **FluidVoice-Labs/fluid-speech-pro** (Parakeet v3 fine-tune) | 6.12 (07-12) | 3,649 | 83.9 | 0.63B, ~2.5 GB | 25 European | CC-BY-4.0, yes (credit "Fluid Speech Pro by FluidVoice") | No | Yes, plus optional filler-removal "clean mode" (not in GGUF) | [card](https://huggingface.co/FluidVoice-Labs/fluid-speech-pro) (Nov 2026; ONNX via sherpa-onnx/onnx-asr, GGUF, MLX, Core ML) |
| moondream/parakeet-ultra (Parakeet v3 fine-tune) | 6.58 (07-12) | 1,135 | 84.4 | 0.6B | 25 | CC-BY-4.0, yes | No | Yes | [card](https://huggingface.co/moondream/parakeet-ultra) |
| FermionResearch/Phonon-2.5-English | 7.04 (07-12) | 1,954 | 82.1 | 0.6B (158 MB quantized) | English | CC-BY-4.0, yes | No | Yes (inherits Parakeet) | [card](https://huggingface.co/FermionResearch/Phonon-2.5-English) |
| nvidia/canary-qwen-2.5b | 6.83 (07-12) | 863 | 83.2 | 2.5B | English | CC-BY-4.0, yes | No | Yes [per NVIDIA card, not re-checked] | leaderboard |
| nvidia/canary-1b-v2 | 8.31 (07-12) | 1,775 | 75.8 | 1B | 25 | CC-BY-4.0, yes | No | Yes [not re-checked] | leaderboard |
| nvidia/nemotron-speech-streaming-en-0.6b | 7.25 (07-12) | 1,053 | 75.6 | 0.6B | English | NVIDIA Open Model License, commercial OK | **Yes**, 80/160/560/1120 ms chunks (WER 8.43 → 6.93 on the card's old-mix average) | Yes | [card](https://huggingface.co/nvidia/nemotron-speech-streaming-en-0.6b) (2026-03-13) |
| openai/whisper-large-v3 | 8.17 (07-12) | 456 | 87.3 | 2B listed (1.55B per OpenAI [unverified here]), ~3.1 GB | 99 | Apache-2.0, yes | No (30 s windows) | Yes | leaderboard |
| openai/whisper-large-v3-turbo | 8.46 (07-12) | 800 | 85.8 | 809M (4 decoder layers vs 32) | 99 | MIT, yes | No | Yes | [card](https://huggingface.co/openai/whisper-large-v3-turbo) |
| TheStageAI/thewhisper-large-v3-turbo | 5.97 (07-12) | 1,231 | 83.1 | 0.8B | 39 | CC-BY-4.0, yes | No | Yes [not checked] | leaderboard |
| distil-whisper/distil-large-v3.5 | 6.94 (11-09); 8.31 (20-05, old mix) | 900 | n/a | 0.8B | English | MIT, yes | No | Yes | leaderboard older snapshots |
| Qwen/Qwen3-ASR-1.7B | 6.25 (07-12) | 809 | 86.6 | ~2B | 52 (30 langs + 22 dialects) | Apache-2.0, yes | Yes, but only on the vLLM backend | Not stated on card | [card](https://huggingface.co/Qwen/Qwen3-ASR-1.7B) |
| Qwen/Qwen3-ASR-0.6B | 7.11 (07-12) | 729 | 80.8 | 0.78B | 52 | Apache-2.0, yes | vLLM only | Not stated | leaderboard |
| CohereLabs/cohere-transcribe-03-2026 | 6.52 (07-12) | 889 | 79.6 | 2B | 14 | Apache-2.0, yes | No | [not checked] | leaderboard |
| ibm-granite/granite-speech-5.0-2b | 6.66 (07-12) | 496 | 72.9 | 2.3B | 6 | Apache-2.0, yes | No | [not checked] | leaderboard |
| ibm-granite/granite-speech-5.0-470m-turboctc | 7.55 (07-12) | 4,332 | 58.0 | 0.47B | English | Apache-2.0 (the `-nc` variant is non-commercial) | "Streaming-style" CTC | [not checked] | leaderboard |
| mistralai/Voxtral-Mini-3B-2507 | 8.30 (07-12) | 176 | 84.7 | ~5B | 8 | Apache-2.0, yes | No | Yes [not re-checked] | leaderboard |
| mistralai/Voxtral-Small-24B-2507 | 7.36 (07-12) | 100 | 88.1 | 24B | 8 | Apache-2.0 | No | Yes | leaderboard (too big for a typical PC) |
| mistralai/Voxtral-Mini-4B-Realtime-2602 | 9.36 (07-12) | 96 | 83.7 | 4B, needs a GPU with ≥16 GB | 13 | Apache-2.0, yes | **Yes**, delay set from 80 ms to 2.4 s (480 ms recommended) | Not stated | [card](https://huggingface.co/mistralai/Voxtral-Mini-4B-Realtime-2602) |
| kyutai/stt-2.6b-en | 7.48 (11-09) | 135 | n/a | 2.6B | English | CC-BY-4.0, yes | **Yes**, 2.5 s delay | Yes | [1B card](https://huggingface.co/kyutai/stt-1b-en_fr) |
| kyutai/stt-1b-en_fr | not listed | n/a | n/a | 1B | EN, FR | CC-BY-4.0 | **Yes**, 0.5 s delay, semantic VAD | Yes | [card](https://huggingface.co/kyutai/stt-1b-en_fr) |
| microsoft/Phi-4-multimodal-instruct | 6.56 (11-09) | 162 | n/a | 6B (~11 GB) | 8 | MIT, yes | No | [not checked] | leaderboard 11-09 |
| Moonshine streaming medium / small / base / tiny | 10.84 / 10.86 / 12.01 / 15.64 (20-05, old mix) | 448–753 | n/a | 245M / 123M / 61M / 27M | English (others available) | MIT; legacy non-English models are non-commercial | **Yes** (Moonshine v2, sliding-window encoder) | Yes [not re-checked] | [GitHub](https://github.com/moonshine-ai/moonshine), [paper 2602.12241](https://arxiv.org/abs/2602.12241) |

Newer 2026 releases near the top of the current board. Most are too big or too restrictive for a free desktop app:

- ishiki-asr-1.0: 4.95 WER, 13B ensemble, CC-BY-4.0
- oruk-fourier-2b: 5.18 WER, **CC-BY-NC** (not commercial)
- KrokoMusci: 5.29 WER, Kroko community license
- Musci-ASR-qwen: 5.47 WER, 2B, Apache-2.0
- NVIDIA Nemotron-3.5-Transcribe-30B-A4B: 6.17 WER, 33.7B, OpenMDW license

All from the 07-12-2026 snapshot.

**Takeaways for dictation**

- The Parakeet 0.6B family sits on the accuracy-versus-speed sweet spot. It is about 1.3 WER points better than Whisper large-v3-turbo on the current mix, at 7x or more the throughput. It also outputs punctuation and casing.
- Whisper still wins on entity accuracy (VCB 87.3 for large-v3, 85.8 for turbo, versus 78.8 for Parakeet v3) and covers 99 languages. Handy's community describes Whisper as "higher accuracy... especially on complex or technical language, but slower" ([Better Stack guide](https://betterstack.com/community/guides/ai/handy-offline/)). Offer it as a second engine.
- Parakeet v2 (English) scores clearly better than v3 on entities (85.7 vs 78.8). Use v2 as the English default and v3 or Fluid Speech Pro when the user needs another language.

---

## 2. Runtimes for Windows

| Runtime | Models | Windows GPU | CPU | Packaging | Notes / source |
|---|---|---|---|---|---|
| **sherpa-onnx** (k2-fsa) | Parakeet TDT (int8), Whisper, Moonshine, SenseVoice, streaming Zipformer, Qwen3-ASR | ONNX Runtime; the README doesn't list CUDA or DirectML providers [CUDA/DirectML builds unverified here] | Yes, Windows x64/x86/arm64 | Bindings for C, C++, **C#, Rust, Node, Python** and more. Easy to bundle in Tauri, Electron or .NET | Apache-2.0. [GitHub](https://github.com/k2-fsa/sherpa-onnx) |
| **transcribe-rs** (cjpais, used by Handy) | Parakeet, Canary, Cohere, Moonshine (incl. streaming), SenseVoice, GigaAM, Whisper (via whisper.cpp), plus OpenAI cloud | ORT: CUDA, **DirectML** (pick it explicitly; not in Auto), WebGPU. whisper.cpp: Vulkan, CUDA | Parakeet int8 ~20x real time on Ryzen 5700X, ~5x on i5-6500 | Native Rust, ideal for Tauri | MIT, v0.3.0. [GitHub](https://github.com/cjpais/transcribe-rs) |
| **transcribe.cpp** (handy-computer) | 16 families, 60+ variants as GGUF: Whisper, Parakeet (incl. streaming `parakeet-unified-en-0.6b`), Moonshine, Canary, Granite, Voxtral, Qwen3-ASR, Nemotron, plus VAD and end-of-turn models | CUDA, **Vulkan** (documented Windows build) | tinyBLAS CPU path | Bindings for Python, TS, Rust, Swift. No releases published yet | MIT, 2026. [GitHub](https://github.com/handy-computer/transcribe.cpp) |
| **whisper.cpp** | Whisper only | CUDA, **Vulkan** (any vendor), OpenVINO (Intel), Ryzen AI NPU | AVX, OpenBLAS | MSVC and MinGW. Bindings for Rust, JS, .NET, Python and more | MIT. Memory: large ~3.9 GB, medium ~2.1 GB. Built-in Silero VAD. [GitHub](https://github.com/ggml-org/whisper.cpp) |
| **faster-whisper / CTranslate2** | Whisper, distil, turbo | CUDA 12 + cuDNN 9. On Windows you hand-install DLLs (Purfview archive) | int8 CPU works but is slow on large models | Python only, which makes it heavy to package | 13 min of audio with large-v2 on an RTX 3070 Ti: 59 s int8, 2.9 GB VRAM. [GitHub](https://github.com/SYSTRAN/faster-whisper) |
| **NVIDIA NeMo / Riva** | Parakeet, Canary, Nemotron | CUDA | Slow | Python plus a large PyTorch install. The Nemotron card lists Linux as the preferred OS | Fine for experiments, poor for shipping. [Nemotron card](https://huggingface.co/nvidia/nemotron-speech-streaming-en-0.6b) |
| **NeMo-Speech.cpp / parakeet.cpp** | Parakeet / Nemotron q8_0 GGUF | [unverified] | Yes | C++ | Named on the [v3 card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) and the [Fluid card](https://huggingface.co/FluidVoice-Labs/fluid-speech-pro) |
| **transformers.js / WebGPU** | Whisper, Moonshine | WebGPU | WASM | Runs inside Electron or a webview | **[unverified]** for current speed. transcribe-rs lists WebGPU as an ORT provider |

**Lowest latency for push-to-talk**

- **GPU:** Parakeet through ONNX Runtime CUDA (sherpa-onnx or transcribe-rs) or transcribe.cpp CUDA/Vulkan. Expect roughly **50–150 ms for a 10 s clip on an RTX-class card** [estimate, inferred from RTFx in the thousands; not measured on consumer hardware].
- **CPU:** Parakeet int8 is about **0.5 s for 10 s** on a Ryzen 5700X and about 2 s on an old i5-6500, using transcribe-rs's 20x and 5x figures ([source](https://github.com/cjpais/transcribe-rs)). Whisper turbo on CPU will be several times slower [estimate].
- **Proof the pattern ships:** Handy is a MIT-licensed Tauri app with Whisper (GPU-accelerated, Vulkan on Windows) plus a CPU-optimized Parakeet V3, Silero VAD and an optional LLM post-process step. Its brand assets are not open source ([README](https://raw.githubusercontent.com/cjpais/Handy/main/README.md)). It is the closest reference architecture.

---

## 3. Cloud APIs for optional "cloud mode"

| Provider / model | Price | Streaming | Latency / notes | Free tier | Source |
|---|---|---|---|---|---|
| **OpenAI gpt-transcribe** (2026-07-28) | $0.0045/min ($0.27/hr) | Streamed file transcripts and Realtime turns | Accepts context, keyword hints and language hints. Open ASR WER 6.55, entity match 90.0 (07-12 snapshot) | None noted | [pricing](https://developers.openai.com/api/docs/pricing), [model](https://developers.openai.com/api/docs/models/gpt-transcribe) |
| OpenAI gpt-live-transcribe / gpt-realtime-whisper | $0.017/min | Yes, live | Expensive for dictation | | [pricing](https://developers.openai.com/api/docs/pricing) |
| OpenAI gpt-4o-transcribe / gpt-4o-mini-transcribe / Whisper | ~$0.006 / ~$0.003 / $0.006 per min | | Older generation | | [pricing](https://developers.openai.com/api/docs/pricing) |
| **Groq whisper-large-v3-turbo** | **$0.04/hr** | No | Speed factor 216x. **10 s minimum billed per request**. 25 MB file cap on the free tier | Free tier exists (limits not checked) | [Groq STT docs](https://console.groq.com/docs/speech-to-text) |
| Groq whisper-large-v3 | $0.111/hr | No | 189x | | same |
| **Deepgram Nova-3** (mono) | $0.0043/min batch; $0.0048/min streaming (promo) | Yes | | **$200 credit**, no card | [pricing](https://deepgram.com/pricing) |
| Deepgram Flux (English) | $0.0065/min (promo) | Yes, built for voice agents with turn detection | | same | same |
| **AssemblyAI Dictation API** | **$0.62/hr, LLM cleanup included** | Live endpoint accepts audio still being recorded, up to 120 s | "Typical short clips respond in under one second." Removes filler, resolves self-corrections, punctuates. `rewrite_mode` fast/smart, custom `llm_instruction`, up to 100 keyterms. 32 languages | $50 credit | [pricing](https://www.assemblyai.com/pricing), [docs](https://www.assemblyai.com/docs/dictation.md) |
| AssemblyAI STT-3.7 / Realtime | $0.21/hr async; $0.30/hr realtime (billed for the whole session, including idle) | Yes | universal-3-5-pro has WER 6.47 (07-12) | $50 | [pricing](https://www.assemblyai.com/pricing) |
| **ElevenLabs Scribe v3 / v3 Live** | $0.20/hr batch, $0.22/hr realtime | Yes | v2 Realtime "~150 ms". v3 claims 27% fewer errors than v2. Missing from the current leaderboard snapshot (v2 was 5.63 on 11-09) | Free plan includes some hours (the page contradicts itself: 2.5 vs 4.5 h) | [pricing](https://elevenlabs.io/pricing/api) |
| Speechmatics | $0.45/hr standard, $0.75–0.80/hr enhanced | Yes | | $100 credit, 12 months | [pricing](https://www.speechmatics.com/pricing) |
| Google Chirp (STT V2) | ~$0.016/min standard tier for the first 500K min; $0.003 Dynamic Batch (up to 24 h, useless here) | Yes [not verified per model] | Chirp 3 price **[unverified]**. Chirp 2 had WER 8.08 on the old mix | | [Google pricing](https://cloud.google.com/speech-to-text/pricing/) (page did not render; figures from search snippets) |
| Azure Speech | Prices did not render on the page **[unverified]** | Yes | `azure-speech-09-2026` is #9 overall, WER 5.57 (07-12). Also sells "MAI Transcribe-2" | **5 h/month free (F0)** | [Azure pricing](https://azure.microsoft.com/en-us/pricing/details/cognitive-services/speech-services/) |

**Cost at heavy dictation use** (2 h of audio a month, my arithmetic): Groq turbo about $0.08, gpt-transcribe about $0.54, Deepgram Nova-3 about $0.52, AssemblyAI Dictation about $1.24 including cleanup. All are cheap enough for a bring-your-own-key option.

---

## 4. The post-processing (cleanup) layer

**What Wispr-style cleanup does**
- Removes fillers ("um", "like") and false starts.
- Resolves self-corrections ("at 3, no, at 4" becomes "at 4").
- Adds punctuation, casing and paragraphs.
- Formats lists, numbers, dates, emails and spoken commands ("new paragraph", "comma").
- Adapts tone to the target app.
- Keeps a personal dictionary for names and jargon.

These come from:
- The AssemblyAI Dictation docs ([source](https://www.assemblyai.com/docs/dictation.md)).
- The SuperWhisper S1-mini feature list ([source](https://betterstack.com/community/guides/ai/s1-mini.md)).
- Wispr's CTO, who also describes per-user style preferences, app context and learning from user edits. He calls LLMs' "strong recall but weak precision" for formatting the hard part ([2025-09-26 post](https://wisprflow.ai/research/technical-challenges)).

**Wispr's own latency budget**
- Under 700 ms from end of speech to text on screen.
- About 200 ms for ASR, about 200 ms for the LLM and up to 200 ms for network ([same post](https://wisprflow.ai/research/technical-challenges)).
- The LLM is a fine-tuned Llama on Baseten that must generate 100+ tokens in under 250 ms at p99 ([Baseten case study](https://www.baseten.co/resources/customers/wispr-flow/)).
- Third parties measured Wispr at about 520–534 ms ([summary of Morph and Phonon measurements](https://alphasignal.ai/model/solo-dev-s-phonon-beats-wispr-flow-with-8x-faster-open-source-voice-typing)). Willow, a competitor, quotes 400–900 ms ([source](https://willowvoice.com/blog/speech-to-text-latency-benchmark), not independently tested).

**How much the ASR already does**
- Parakeet, Whisper, Kyutai and Nemotron already output punctuation and casing (model cards above).
- Fluid Speech Pro has an optional filler-removal "clean mode" ([card](https://huggingface.co/FluidVoice-Labs/fluid-speech-pro)).
- The leaderboard normalizer removes fillers, so models aren't rewarded or penalized for leaving them in.
- No ASR resolves self-corrections or applies formatting commands. That still needs an LLM.

**LLM options**

| Option | Latency | Cost | Notes / source |
|---|---|---|---|
| **Gemma 4 E4B, local (Ollama)** | 488 ms median polish step (was 876 ms on a cloud model) | Free | Cue app, Apple Silicon, 227 samples, May 2026. Prompt is ~400 tokens ([Google DeepMind](https://deepmind.google/models/gemma/gemmaverse/cue-ai/)). Windows GPU speed **[unverified]** |
| Qwen3.5 4B (turn **thinking off**) | 280 ms median (hosted, "fast" deployment); score 81/100 at 30 s | | [AssemblyAI bench](https://www.assemblyai.com/blog/best-llms-dictation-cleanup). Thinking mode adds latency with no gain ([OpenWhispr issue](https://github.com/OpenWhispr/openwhispr/issues/512)) |
| Purpose-built tiny cleaners | "Near-instant" on laptop CPU (no numbers) | Free | **S1-mini** (Superwhisper, Qwen3-0.6B fine-tune, 462 MB GGUF, custom license, English only) ([source](https://betterstack.com/community/guides/ai/s1-mini.md)). **Phonon refiner 1.7B** (LFM3 fine-tune; LFM license limits orgs with $10M+ revenue). Phonon claims 65 ms key-up latency on an M4 Max ([card](https://huggingface.co/Infatoshi/phonon-refiner-1.7b), [article](https://alphasignal.ai/model/solo-dev-s-phonon-beats-wispr-flow-with-8x-faster-open-source-voice-typing)) |
| **Claude Haiku 5.5** | **[unverified]** latency, likely a few hundred ms per call [estimate] | $0.10 in / $0.50 out per 1M tokens | A 10 s clip is about 30 words. With a 400-token prompt and ~40 output tokens, cost is about $0.00006 per dictation (my arithmetic). [Pricing](https://platform.claude.com/docs/en/about-claude/pricing) |
| Gemini 2.5 Flash Lite | 700 ms median at 30 s; score 97 (drops to 82 at 2 min) | ~$0.002 per audio hour | [AssemblyAI bench](https://www.assemblyai.com/blog/best-llms-dictation-cleanup), 2026-10-28 data |
| Gemini 4 Argon | 2,000 ms; top score 100 | $0.047/hr | Too slow for push-to-talk. Same source |
| Groq gpt-oss-20b | ~1,000 tokens/s | $0.17 / $0.36 per 1M | [Groq models](https://console.groq.com/docs/models). Cleanup quality not benchmarked here |
| OpenAI gpt-5-nano | [unverified] | $0.05 / $0.40 per 1M | [pricing](https://developers.openai.com/api/docs/pricing) |

**Design tips**
- Rank by latency, then exactness (don't over-edit), then cost ([AssemblyAI](https://www.assemblyai.com/blog/best-llms-dictation-cleanup)).
- Keep the prompt short and stable so it caches.
- Skip the LLM when the transcript is under about 5 words or has no fillers [design suggestion].
- Always keep the raw transcript so the user can undo.

---

## 5. Streaming vs batch for push-to-talk

**Batch on key release is enough.** The user is silent while holding the key, and the only latency they feel is from release to paste. A Parakeet-class model transcribes 10 s of audio in roughly 0.05–0.15 s on GPU [estimate] or about 0.5 s on a modern CPU ([transcribe-rs](https://github.com/cjpais/transcribe-rs)). Streaming models also cost accuracy: Nemotron streaming goes from 6.93 to 8.43 WER as the chunk shrinks from 1.12 s to 0.08 s ([card](https://huggingface.co/nvidia/nemotron-speech-streaming-en-0.6b)), and Voxtral Realtime scores 8.72 FLEURS at 480 ms versus 5.90 offline ([card](https://huggingface.co/mistralai/Voxtral-Mini-4B-Realtime-2602)).

**When streaming helps**
- Live preview text on screen (a UX feature, not a latency fix).
- Very long dictations (60 s and up) on CPU.
- Cloud mode: upload audio while the user is still talking. AssemblyAI's live Dictation endpoint is built for this ([docs](https://www.assemblyai.com/docs/dictation.md)).

A cheap middle ground: run VAD while recording and transcribe finished phrases in the background, so only the last phrase waits for release [design suggestion].

**Expected end-to-end latency, 10 s utterance (release to paste)**

| Setup | ASR | Cleanup | Paste / OS | Total | Basis |
|---|---|---|---|---|---|
| **A. Local GPU:** Parakeet v2 (ORT CUDA or transcribe.cpp) + Gemma 4 E4B / Qwen3.5 4B on the same GPU | ~0.05–0.15 s | ~0.3–0.5 s | ~0.05 s | **~0.4–0.7 s** | ASR inferred from RTFx [estimate]. LLM from Cue's 488 ms median on Apple Silicon. Windows RTX numbers [unverified] |
| **B. Local CPU-only:** Parakeet int8 + Claude Haiku 5.5 (or no LLM) | ~0.5 s (Ryzen 5700X), ~2 s (i5-6500) | ~0.3–0.6 s cloud [estimate]; 0 s if off | ~0.05 s | **~0.9–1.2 s** (ASR only: ~0.55 s) | transcribe-rs CPU numbers. LLM latency [estimate]. A local 4B LLM on CPU would likely add seconds [estimate] |
| **C. Cloud:** AssemblyAI Dictation API (live upload) | combined | combined | ~0.05 s | **under ~1 s** ("typical short clips") | [AssemblyAI docs](https://www.assemblyai.com/docs/dictation.md). Alternative: Groq turbo (~0.05 s compute + network) + Haiku, about 0.5–1 s [estimate] |

For reference, Wispr Flow itself measures about 0.52–0.53 s (third-party) against its own 0.7 s target.

---

## 6. Recommendation

**Default local stack (Windows, NVIDIA GPU)**
1. **ASR:** Parakeet TDT 0.6B v2 for English. Offer Fluid Speech Pro (or Parakeet v3) as "multilingual", and Whisper large-v3-turbo as an "accuracy on jargon / 99 languages" option.
2. **Runtime:** Tauri app with a Rust backend using transcribe-rs (ORT CUDA → DirectML → CPU fallback) or transcribe.cpp (CUDA/Vulkan). This is the proven Handy architecture. sherpa-onnx is the alternative if you prefer C#/.NET or Node/Electron.
3. **VAD:** Silero, to trim silence before ASR. Handy, whisper.cpp and faster-whisper all use it.
4. **Cleanup:** Ollama with Gemma 4 E4B (or Qwen3.5 4B, thinking off), with a short fixed prompt and the raw transcript kept for undo.

**CPU-only fallback**
- Same Parakeet model, int8 ONNX or Q8_0 GGUF (~730 MB): about 0.5 s per 10 s clip on a recent CPU.
- Make cleanup **cloud by default** (Claude Haiku 5.5, bring your own key), or offer a tiny local cleaner. Check the S1-mini and Phonon-refiner licenses first.
- Allow "raw mode", which skips the LLM entirely, since Parakeet already punctuates.

**Optional cloud mode (bring your own key)**
- Simplest, and the best video story: the **AssemblyAI Dictation API**. One call does transcript and Wispr-style cleanup for $0.62/hr, with a $50 free credit.
- Cheapest: **Groq whisper-large-v3-turbo** ($0.04/hr; note the 10 s minimum bill) or **OpenAI gpt-transcribe** ($0.0045/min, strong on entities), plus Haiku 5.5 for cleanup.

**Why not the alternatives**
- Whisper large-v3 is less accurate than Parakeet on the current board and several times slower.
- Voxtral, Kyutai, Qwen3-ASR and Phi-4 need multi-GB GPUs or vLLM/Linux.
- Moonshine is the pick only for very weak hardware (tiny models, streaming), and its accuracy is clearly lower.
- Streaming models give up accuracy for a latency gain push-to-talk doesn't need.

**Licensing pitfalls**
- **CC-BY-4.0** (Parakeet, Canary, Fluid, Phonon-2.5, Kyutai) is commercial-OK but **requires attribution**. Put credits in the About screen and README. Fluid Speech Pro asks for specific wording.
- **Non-commercial, avoid:**
  - parakeet-tdt-1.1b (CC-BY-NC)
  - canary-1b (CC-BY-NC)
  - granite-speech-5.0-470m-turboctc-**nc**
  - soundsgoodai Zipformer (CC-BY-NC)
  - oruk-fourier-2b (CC-BY-NC)
  - Moonshine's legacy non-English models (Moonshine Community License)

  Source for all of these: the leaderboard license column and the [Moonshine README](https://github.com/moonshine-ai/moonshine).
- **Custom licenses, read before shipping:**
  - NVIDIA Open Model License (Nemotron streaming)
  - OpenMDW (Nemotron 3.5)
  - Kroko community license
  - FUTO "ethical use" license
  - LFM Open License (Phonon refiner; $10M revenue cap)
  - S1-mini custom license
  - Llama community license, if you use a Llama-based cleaner
- **Whisper (MIT/Apache), Qwen3-ASR, Cohere Transcribe, Granite (non-nc), Voxtral (Apache-2.0)** are the cleanest licenses.
- **Handy's code is MIT, but its name, logo and brand assets are not open source.** Don't reuse them if you fork it ([README](https://raw.githubusercontent.com/cjpais/Handy/main/README.md)).
- Leaderboard aside: the URGENT24 *noisy* benchmark set is research/non-commercial. That only matters if you redistribute the test data, not the models.

---

## Open questions / things to verify by testing

- Real single-utterance latency of Parakeet on Kevin's GPU through ORT CUDA vs DirectML vs transcribe.cpp Vulkan. Nothing above measures consumer Windows hardware except transcribe-rs's CPU figures.
- Gemma 4 E4B / Qwen3.5 4B cleanup latency on a Windows RTX card with Ollama.
- Claude Haiku 5.5 time to first token and total time for a ~40-token rewrite.
- Why ElevenLabs Scribe and Deepgram are absent from the 07-12-2026 leaderboard snapshot (filtered out, or removed?).
- Azure and Google Chirp 3 current per-hour prices (pages did not render).
