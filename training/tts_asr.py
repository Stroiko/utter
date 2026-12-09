"""v2: real Parakeet transcripts of the dictated inputs.

A Windows voice (System.Speech, already on every Windows PC) reads each sampled input aloud, and
Parakeet transcribes the audio the way Utter does. The transcript replaces the tidy input:

- edits: (transcript -> the same clean target), kept only when the guard accepts it (the words
  came through unchanged);
- unchanged examples: (transcript -> transcript), so the model learns to leave messy text alone.

Train-split topics give data/asr_train.jsonl (mixed into training by build_dataset.py); test-split
topics give data/asr_test.jsonl (the fixed messy test set). The audio is temporary and deleted.

Run (from the repo root): python -I training/tts_asr.py [--train N] [--test N]
"""

import json
import pathlib
import random
import shutil
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).parent
sys.path.insert(0, str(HERE))
from guard import check  # noqa: E402

DATA = HERE / "data"
SRC_TAURI = HERE.parent / "src-tauri"

# Reads lines of "<wav path>\t<voice>\t<rate>\t<text>" from a file and writes 16 kHz mono WAVs.
SPEAK = r"""
param([string]$List)
Add-Type -AssemblyName System.Speech
$s = New-Object System.Speech.Synthesis.SpeechSynthesizer
$fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
foreach ($line in [System.IO.File]::ReadAllLines($List, [System.Text.Encoding]::UTF8)) {
  $p = $line.Split("`t", 4)
  $s.SelectVoice($p[1]); $s.Rate = [int]$p[2]
  $s.SetOutputToWaveFile($p[0], $fmt); $s.Speak($p[3]); $s.SetOutputToNull()
}
"""
VOICES = ["Microsoft David Desktop", "Microsoft Zira Desktop"]


def sample(rows, n, rng):
    """Half edits (every skill), half unchanged examples; clean pairs only."""
    clean = [r for r in rows if not r.get("noisy")]
    edits = [r for r in clean if r["skill"] != "same"]
    same = [r for r in clean if r["skill"] == "same"]
    rng.shuffle(edits)
    rng.shuffle(same)
    return edits[: n // 2] + same[: n - n // 2]


def transcribe(items, work: pathlib.Path, rng):
    lst = work / "speak.txt"
    lines = []
    for i, it in enumerate(items):
        text = it["input"].replace("\t", " ").replace("\n", " ")
        lines.append(f"{work / f'{i}.wav'}\t{rng.choice(VOICES)}\t{rng.choice([-1, 0, 0, 1, 2])}\t{text}")
    lst.write_text("\n".join(lines), encoding="utf-8")
    ps1 = work / "speak.ps1"
    ps1.write_text(SPEAK, encoding="utf-8")
    subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(ps1), "-List", str(lst)], check=True)
    wavs = "\n".join(str(work / f"{i}.wav") for i in range(len(items)))
    res = subprocess.run(
        ["cargo", "run", "--release", "--quiet", "--example", "transcribe_batch"],
        cwd=SRC_TAURI, input=wavs, capture_output=True, text=True, encoding="utf-8", check=True,
    )
    by_wav = {}
    for line in res.stdout.splitlines():
        if line.startswith("{"):
            o = json.loads(line)
            by_wav[o["wav"]] = o["text"]
    return [by_wav.get(str(work / f"{i}.wav"), "") for i in range(len(items))]


def build(split: str, n: int, seed: int):
    if n <= 0:
        return
    rows = [json.loads(l) for l in (DATA / f"{split}.jsonl").open(encoding="utf-8")]
    rng = random.Random(seed)
    items = sample(rows, n, rng)
    work = pathlib.Path(tempfile.mkdtemp(prefix="utter-tts-"))
    try:
        texts = transcribe(items, work, rng)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    kept, changed, lost = [], 0, 0
    for it, heard in zip(items, texts):
        same = it["skill"] == "same"
        target = heard if same else it["output"]
        if not heard or not check(heard, target) or (same and not check(it["input"], heard)):
            lost += 1  # words came through differently (e.g. "one" -> "1"): not a usable pair
            continue
        changed += heard != it["input"]
        # "noisy" only when Parakeet's punctuation differs from the tidy input (the voices often
        # read punctuation back faithfully).
        kept.append({"skill": it["skill"], "noisy": heard != it["input"], "asr": True, "tidy": it["input"], "input": heard, "output": target})
    out = DATA / f"asr_{split}.jsonl"
    with out.open("w", encoding="utf-8") as f:
        for k in kept:
            f.write(json.dumps(k, ensure_ascii=False) + "\n")
    print(f"{split}: {len(kept)} kept of {len(items)} ({changed} punctuated differently from the tidy input, {lost} lost) -> {out}")


def main():
    arg = lambda name, default: int(sys.argv[sys.argv.index(name) + 1]) if name in sys.argv else default
    build("test", arg("--test", 600), 21)
    build("train", arg("--train", 4000), 22)


if __name__ == "__main__":
    main()
