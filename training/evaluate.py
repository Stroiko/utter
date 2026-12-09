"""Step 5: score a model served by llama-server (CPU build, as the app will run it) on held-out data.

Test sets: data/test.jsonl (topics never seen in training) and handwritten_cases.py (written for
testing only; never trained on). Reports, per skill: exact match of the raw output, exact match
after the safety check (what Utter would paste), how often the check rejected the output, and
latency. "Change nothing" is the baseline to beat.

Run: python -I training/evaluate.py <port> <label> [--limit N]
"""

import json
import pathlib
import random
import statistics
import sys
import time
import urllib.request

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from guard import check  # noqa: E402
from handwritten_cases import CASES  # noqa: E402
from train import SYSTEM  # noqa: E402  (same prompt as training)


def ask(port: int, text: str):
    body = json.dumps({
        "messages": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": text}],
        "temperature": 0, "max_tokens": 300, "cache_prompt": True,
    }).encode()
    req = urllib.request.Request(f"http://127.0.0.1:{port}/v1/chat/completions", body, {"Content-Type": "application/json"})
    t0 = time.perf_counter()
    with urllib.request.urlopen(req, timeout=120) as r:
        out = json.load(r)["choices"][0]["message"]["content"]
    return out.replace("<think>", "").replace("</think>", "").strip(), (time.perf_counter() - t0) * 1000


def norm(s: str) -> str:
    s = s.replace("“", '"').replace("”", '"').replace("’", "'").replace("‘", "'")
    return "\n".join(line.rstrip() for line in s.strip().splitlines())


def score(port: int, label: str, items):
    by = {}
    times = []
    for it in items:
        out, ms = ask(port, it["input"])
        times.append(ms)
        ok = check(it["input"], out)
        final = out if ok else it["input"]
        s = by.setdefault(it["skill"], {"n": 0, "raw": 0, "final": 0, "rejected": 0, "baseline": 0})
        s["n"] += 1
        s["raw"] += norm(out) == norm(it["output"])
        s["final"] += norm(final) == norm(it["output"])
        s["rejected"] += not ok
        s["baseline"] += norm(it["input"]) == norm(it["output"])
    times.sort()
    print(f"\n== {label}: median {statistics.median(times):.0f} ms, p95 {times[int(len(times) * 0.95) - 1]:.0f} ms")
    print(f"{'skill':10s} {'n':>4s} {'right':>7s} {'after check':>12s} {'rejected':>9s} {'no-change baseline':>19s}")
    for k, s in sorted(by.items()):
        pct = lambda v: f"{100 * v / s['n']:.0f}%"
        print(f"{k:10s} {s['n']:4d} {pct(s['raw']):>7s} {pct(s['final']):>12s} {pct(s['rejected']):>9s} {pct(s['baseline']):>19s}")


def main():
    port, label = int(sys.argv[1]), sys.argv[2]
    limit = int(sys.argv[sys.argv.index("--limit") + 1]) if "--limit" in sys.argv else 600
    rows = [json.loads(l) for l in (pathlib.Path(__file__).parent / "data" / "test.jsonl").open(encoding="utf-8")]
    random.Random(3).shuffle(rows)
    ask(port, "Warm up.")
    score(port, f"{label} / held-out topics ({min(limit, len(rows))})", rows[:limit])
    hand = [{"skill": c, "input": i, "output": o or i} for c, i, o in CASES]
    score(port, f"{label} / hand-written ({len(hand)})", hand)
    # The frozen final exam: only when deciding whether to ship (--exam).
    if "--exam" in sys.argv:
        exam = [json.loads(l) for l in (pathlib.Path(__file__).parent / "data" / "exam.jsonl").open(encoding="utf-8")]
        score(port, f"{label} / FINAL EXAM ({len(exam)})", exam)


if __name__ == "__main__":
    main()
