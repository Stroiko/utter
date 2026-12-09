"""Step 5: score models served by llama-server (CPU build, as the app will run them), side by side.

Test sets:
- held-out topics (data/test.jsonl, clean and "noisy" rows reported apart);
- messy (data/asr_test.jsonl): real Parakeet transcripts of held-out dictations (tts_asr.py);
- hand-written (handwritten_cases.py) and real misses (real_misses.py): never trained on;
- the frozen final exam (data/exam.jsonl, --exam): only when deciding whether to ship.

Per skill: how often the pasted text (the model's answer if the safety check accepts it, else the
input) is exactly right, and how often the check rejected the answer. "no change" is the baseline.

Run: python -I training/evaluate.py v1=<port> [v2=<port>] [--limit N] [--exam]
"""

import json
import pathlib
import random
import statistics
import sys
import time
import urllib.request

HERE = pathlib.Path(__file__).parent
sys.path.insert(0, str(HERE))
from guard import check, words  # noqa: E402
from handwritten_cases import CASES  # noqa: E402
from real_misses import MISSES  # noqa: E402

SYSTEM = "Format this dictation. Add quotation marks, list layout and self-corrections where needed; otherwise return it unchanged."


FORMAT_TIMEOUT_MS = 1500  # the app's limit (src-tauri/src/formatting/client.rs)


def ask(port: int, text: str, timeout: float = 2):
    """(answer, ms) the way the app asks; the answer is None where the app would not use it (cut
    off at max_tokens, or slower than the app waits)."""
    estimate = len(text) // 3 + 16
    body = json.dumps({
        "messages": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": text}],
        "temperature": 0, "max_tokens": min(max(estimate * 2, 16), 512), "cache_prompt": True,
    }).encode()
    req = urllib.request.Request(f"http://127.0.0.1:{port}/v1/chat/completions", body, {"Content-Type": "application/json"})
    t0 = time.perf_counter()
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            reply = r.read().decode("utf-8")
    except Exception:  # timeouts, refused or cut-off replies: the app falls back too
        return None, (time.perf_counter() - t0) * 1000
    ms = (time.perf_counter() - t0) * 1000
    if ms > FORMAT_TIMEOUT_MS:
        return None, ms
    return parse_reply(reply), ms


def parse_reply(raw: str):
    """The app's parse_reply (src-tauri/src/formatting/client.rs): drop one <think>...</think>
    block, None if cut off (a finish_reason other than "stop") or empty."""
    try:
        choice = json.loads(raw)["choices"][0]
        content = choice["message"]["content"]
    except (ValueError, KeyError, IndexError, TypeError):
        return None
    if not isinstance(content, str):
        return None
    a, b = content.find("<think>"), content.find("</think>")
    if a != -1 and b != -1 and a < b:
        content = content[:a] + content[b + len("</think>"):]
    reason = choice.get("finish_reason")
    if isinstance(reason, str) and reason != "stop":
        return None
    return content.strip() or None


def norm(s: str) -> str:
    s = s.replace("“", '"').replace("”", '"').replace("’", "'").replace("‘", "'")
    return "\n".join(line.rstrip() for line in s.strip().splitlines())


def group(it) -> str:
    return it["skill"] + (" noisy" if it.get("noisy") else "")


def score(port: int, items):
    """{group: {"n", "final", "rejected", "baseline"}}, median ms."""
    by, times = {}, []
    for it in items:
        out, ms = ask(port, it["input"])
        times.append(ms)
        ok = out is not None and check(it["input"], out)
        final = out if ok else it["input"]
        s = by.setdefault(group(it), {"n": 0, "final": 0, "rejected": 0, "baseline": 0})
        s["n"] += 1
        s["final"] += norm(final) == norm(it["output"])
        s["rejected"] += not ok
        s["baseline"] += norm(it["input"]) == norm(it["output"])
    return by, statistics.median(times) if times else 0


def report(title: str, items, models):
    results = {label: score(port, items) for label, port in models}
    print(f"\n== {title} ({len(items)})   " + "   ".join(f"{l}: median {ms:.0f} ms" for l, (_, ms) in results.items()))
    labels = list(results)
    print(f"{'skill':22s} {'n':>4s} " + " ".join(f"{l + ' right':>10s} {l + ' rej':>7s}" for l in labels) + f" {'no change':>10s}")
    first = results[labels[0]][0]
    totals = {l: 0 for l in labels}
    for k in sorted(first):
        n = first[k]["n"]
        cols = []
        for l in labels:
            s = results[l][0][k]
            totals[l] += s["final"]
            cols.append(f"{100 * s['final'] / n:9.0f}% {100 * s['rejected'] / n:6.0f}%")
        print(f"{k:22s} {n:4d} " + " ".join(cols) + f" {100 * first[k]['baseline'] / n:9.0f}%")
    print(f"{'ALL':22s} {len(items):4d} " + " ".join(f"{totals[l]:>10d} {'':>7s}" for l in labels))
    # The rows that are both messy and need an edit: what v2 was built for.
    messy = [k for k in first if k.endswith(" noisy") and not k.startswith("same")]
    if messy:
        n = sum(first[k]["n"] for k in messy)
        print(f"{'MESSY EDITS':22s} {n:4d} " + " ".join(f"{sum(results[l][0][k]['final'] for k in messy):>10d} {'':>7s}" for l in labels))


def main():
    models = [(a.split("=")[0], int(a.split("=")[1])) for a in sys.argv[1:] if "=" in a]
    limit = int(sys.argv[sys.argv.index("--limit") + 1]) if "--limit" in sys.argv else 800
    for _, port in models:
        ask(port, "Warm up.", timeout=120)
    load = lambda name: [json.loads(l) for l in (HERE / "data" / name).open(encoding="utf-8")]
    rows = load("test.jsonl")
    # train.py picks its best checkpoint on 500 of these rows (seed 2); leave them out here.
    picked = list(rows)
    random.Random(2).shuffle(picked)
    # Noisy and spoken versions of a picked row share its text or its answer, so they go too.
    # Compared by words, so a version that differs only in punctuation counts as the same row.
    key = lambda t: " ".join(words(t)) if t else None
    used = {key(r["input"]) for r in picked[:500]} | {key(r["output"]) for r in picked[:500]}
    unused = lambda r: not ({key(r["input"]), key(r["output"]), key(r.get("tidy"))} & used)
    random.Random(3).shuffle(rows)
    rows = [r for r in rows if unused(r)]
    report("held-out topics (not used to pick the checkpoint)", rows[:limit], models)
    if (HERE / "data" / "asr_test.jsonl").exists():
        spoken = [r for r in load("asr_test.jsonl") if unused(r)]
        report("messy: real Parakeet transcripts of held-out dictations", spoken, models)
    report("hand-written", [{"skill": c, "input": i, "output": o or i} for c, i, o in CASES], models)
    report("real misses", [{"skill": c, "input": i, "output": o or i} for c, i, o in MISSES], models)
    if "--exam" in sys.argv:
        report("FINAL EXAM", load("exam.jsonl"), models)


if __name__ == "__main__":
    main()
