"""The frozen final exam: realistic, messy dictations unlike the training data (long multi-sentence
notes, code talk, names from many cultures, requests aimed at an AI, already-quoted text, casual
chat). None of them needs an edit, so the right answer is always the input unchanged. Built once;
never used to choose training data. Look at it only before shipping a model.

Run: python -I training/build_exam.py   (reads data/exam_raw.jsonl, writes data/exam.jsonl)
"""

import json
import pathlib
import random
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from build_dataset import clean  # noqa: E402

DATA = pathlib.Path(__file__).parent / "data"
PER_KIND = 34


def main():
    rows = [json.loads(l) for l in (DATA / "exam_raw.jsonl").open(encoding="utf-8")]
    rng = random.Random(11)
    by = {}
    for r in rows:
        t = clean(r["text"])
        if len(t) < 12:
            continue
        quotes = t.count('"')
        if r["skill"] == "formatted":
            if quotes == 0 or quotes % 2:
                continue
        elif quotes or re.search(r"^\s*(?:\d+[.)]|[-*])\s", t):
            continue
        by.setdefault(r["skill"], []).append(t)
    exam = []
    for kind, texts in sorted(by.items()):
        rng.shuffle(texts)
        exam += [{"skill": f"exam-{kind}", "input": t, "output": t} for t in texts[:PER_KIND]]
    with (DATA / "exam.jsonl").open("w", encoding="utf-8") as f:
        for e in exam:
            f.write(json.dumps(e, ensure_ascii=False) + "\n")
    print({k: min(len(v), PER_KIND) for k, v in by.items()}, "total", len(exam))


if __name__ == "__main__":
    main()
