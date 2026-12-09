"""Step 2: turn generated, finished text into (dictated input -> formatted output) pairs.

Every pair is built backwards from the finished text (remove the quotes, speak the list, insert the
correction), then checked with guard.check(); pairs that fail are dropped. Train and test are split
by topic, so the test set's topics never appear in training.

Run: python -I training/build_dataset.py   (reads data/raw.jsonl, writes data/train.jsonl, data/test.jsonl)
"""

import json
import pathlib
import random
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from guard import check  # noqa: E402
from asr_noise import noisy  # noqa: E402

DATA = pathlib.Path(__file__).parent / "data"
SYSTEM = "Format this dictation. Add quotation marks, list layout and self-corrections where needed; otherwise return it unchanged."
NOISE_SHARE = 0.5  # v2: this share of pairs also gets a copy with speech-recognition punctuation noise
TEST_TOPICS = {"a wedding", "car maintenance", "a sales call", "spreadsheet formulas", "a pet at the vet", "a research paper"}
QUOTE = re.compile(r'"([^"]+)"')
SINGLE_QUOTED = re.compile(r"(?<![\w'])'([^'\n]{1,60}?)'(?![\w'])")
PHRASE_CUES = ["or actually make it", "make it", "make that", "actually make that", "scratch that,", "or actually"]
CORRECTION_CUES = ["actually", "no", "no, I mean", "sorry", "wait", "or rather", "I mean", "sorry, I mean"] + PHRASE_CUES
NUMBER_WORDS = ["one", "two", "three", "four", "five", "six"]
ORDINALS = ["first", "second", "third", "fourth", "fifth", "sixth"]
SPEECH_VERBS = r"(said|says|asked|asks|told me|told us|told him|told her|told them|replied|wrote|texted|added|answered|shouted|whispered|yelled|explained|messaged|emailed|announced|warned|insisted)"


def clean(text: str) -> str:
    text = text.strip().strip("-*• ").strip()
    text = text.replace("“", '"').replace("”", '"').replace("’", "'").replace("‘", "'")
    text = re.sub(r"^\d+[.)]\s+", "", text)
    # The generator sometimes wraps the whole line in quotes.
    if len(text) > 2 and text[0] == '"' and text[-1] == '"' and text.count('"') == 2:
        text = text[1:-1].strip()
    # ...and quotes mentioned words with single quotes: 'Done' -> "Done" (apostrophes untouched).
    return SINGLE_QUOTED.sub(lambda m: '"' + m.group(1) + '"', text)


# Rule A (Kevin, 2026-12-08): quote only words talked about AS WORDS. A quoted span is kept only
# when introduced like one ("type ...", "set it to ...", "the word ...", "options are ..."), and
# never when it names a thing ("the Submit button", "the Status field").
MENTION_CUE = re.compile(
    r"(?:\b(?:type|typing|typed|enter|entering|entered|write|writing|say|saying|reply with|respond with|"
    r"answer|answered|search for|searching for|look for|spell|spelled|called|named|reads|says|"
    r"keep saying|keeps saying|kept saying|stop saying|avoid saying|"
    r"contains|contain|containing|includes|include|including|starts with|start with|ends with|end with|"
    r"matches|match|equals|means|meaning|stands for|short for|abbreviation for|"
    r"values are|operators are|commands are|statuses are|modes are|types are|supports|accepts|allowed values are|"
    r"one of|any of|is either|are either|options|choices|following|"
    r"(?:set|change|changed|changes|update|updated|switch|switched|rename|renamed|move|moved)(?: \S+){0,4} to|"
    r"(?:mark|marked|label|labelled|labeled|tag|tagged|flag|flagged)(?: \S+){0,3} as|"
    r"the (?:word|words|term|terms|phrase|phrases|expression|answer|answers|reply)|"
    r"word|words|term|terms|phrase|phrases|options are|choices are|choose|chose|select|pick|between|either)"
    r"|:)\s*$",
    re.I,
)
THING_NOUN = re.compile(
    r"^[\"]?\s*(?:button|buttons|key|keys|field|fields|function|functions|formula|menu|column|columns|setting|settings|"
    r"tab|tabs|icon|link|page|section|folder|file|files|app|feature|dashboard|report|channel|template|sheet|cell|"
    r"window|panel|screen|toggle|checkbox|box|dropdown|filter|level|rate|mode)\b",
    re.I,
)


def keep_rule_a_quotes(t: str) -> str:
    """Removes quotes Rule A doesn't allow; keeps the sentence."""
    out, pos, prev_kept_end = [], 0, None
    for m in QUOTE.finditer(t):
        before, after = t[pos:m.start()], t[m.end():]
        joined = prev_kept_end is not None and re.fullmatch(r"\s*(?:,|,? ?(?:and|or))\s*", t[prev_kept_end:m.start()])
        ok = (bool(MENTION_CUE.search(t[: m.start()])) or bool(joined)) and not THING_NOUN.match(after.lstrip())
        ok = ok and not re.fullmatch(r"[A-Z0-9_]{2,}", m.group(1))  # SUM, F9: names
        out.append(before + (m.group(0) if ok else m.group(1)))
        prev_kept_end = m.end() if ok else None
        pos = m.end()
    return "".join(out) + t[pos:]


def mention_pair(t: str):
    spans = QUOTE.findall(t)
    if not 1 <= len(spans) <= 4 or t.count('"') != 2 * len(spans):
        return None
    if any(len(s.split()) > 5 or s.strip() != s for s in spans):
        return None
    t = keep_rule_a_quotes(t)
    if '"' not in t:
        return t, t  # nothing qualified: an unchanged example (names and nouns stay unquoted)
    # Mentioned words keep commas and full stops outside the quotes: "is", "is not", and "starts with".
    t = re.sub(r'([.,;:])"', r'"\1', t)
    return t.replace('"', ""), t


def speech_pair(t: str):
    if t.count('"') != 2:
        return None
    m = re.search(SPEECH_VERBS + r', "([^"]+)"', t)
    if m:  # Speaker said, "Words." -> Speaker said words.
        words = m.group(2)
        first = words.split()[0]
        if first != "I" and not first.startswith("I'"):
            words = words[0].lower() + words[1:]
        return t[: m.start()] + m.group(1) + " " + words + t[m.end():], t
    m = re.match(r'"([^"]+)" (.+)$', t)  # "Words," she said. -> Words, she said.
    if m and re.search(SPEECH_VERBS, m.group(2)):
        return m.group(1) + " " + m.group(2), t
    return None


QUOTE_FIRST = re.compile(
    r'^"([^"]+?)([,?!])" ' + SPEECH_VERBS[:-1] + r'|admitted|suggested|reminded us|noted|called out)'
    + r" ((?:the |a |an |my |our |his |her |their |your )?[A-Za-z][\w'-]*(?: [A-Za-z][\w'-]*){0,2})\.$"
)
# '"We are late," she said.' / '"Ready?" Sam asked.'
QUOTE_FIRST_SUBJECT = re.compile(
    r'^"([^"]+?)([,?!])" (he|she|they|we|I|you|[A-Z][a-z]+) (said|asked|replied|wrote|texted|added|answered|shouted|whispered|yelled|explained|admitted)\.$'
)
PRONOUN_SUBJECTS = {"he": "He", "she": "She", "they": "They", "we": "We", "i": "I", "you": "You"}


def speaker_first(t: str):
    """'"Add salt," said the chef.' -> 'The chef said, "Add salt."' (and '"Go," she said.')."""
    m = QUOTE_FIRST.match(t)
    if m:
        words, mark, verb, subject = m.group(1), m.group(2), m.group(3), m.group(4)
    else:
        m = QUOTE_FIRST_SUBJECT.match(t)
        if not m:
            return None
        words, mark, subject, verb = m.group(1), m.group(2), m.group(3), m.group(4)
    if subject.lower() in PRONOUN_SUBJECTS:
        subject = PRONOUN_SUBJECTS[subject.lower()]
    else:
        subject = subject[0].upper() + subject[1:]
    end = "." if mark == "," else mark
    return f'{subject} {verb}, "{words}{end}"'


def options_sentence(line: str, rng: random.Random):
    """{"before": "The allowed values are", "options": [...], "after": "."} -> the sentence, quoted."""
    try:
        obj = json.loads(line)
        before, opts, after = obj["before"].strip(), [o.strip() for o in obj["options"]], obj.get("after", "").strip()
    except (ValueError, KeyError, AttributeError, TypeError):
        return None
    if not 2 <= len(opts) <= 5 or any(not re.search(r"[A-Za-z0-9]", o) or '"' in o or len(o.split()) > 4 for o in opts):
        return None
    joiner = rng.choice(["and", "or"])
    quoted = [f'"{o}"' for o in opts]
    listed = f"{quoted[0]} {joiner} {quoted[1]}" if len(quoted) == 2 else ", ".join(quoted[:-1]) + f", {joiner} {quoted[-1]}"
    after = after if after in ("", ".", "?", "!") or after[0] in ",.;:?!" else " " + after
    t = f"{before[0].upper()}{before[1:]} {listed}{after}"
    return t if t[-1] in ".?!" else t + "."


def told_sentence(line: str):
    """{"speaker": "my manager", "told": "told me", "words": "Take the day off."} -> My manager told me, "Take the day off." """
    try:
        obj = json.loads(line)
        speaker, told, words = obj["speaker"].strip(), obj["told"].strip(), obj["words"].strip()
    except (ValueError, KeyError, AttributeError, TypeError):
        return None
    if not re.fullmatch(r"told (me|him|her|us|them)", told) or not words or '"' in words or words[-1] not in ".?!":
        return None
    return f'{speaker[0].upper()}{speaker[1:]} {told}, "{words[0].upper()}{words[1:]}"'


def slot_pair(t: str, rng: random.Random, phrase_only: bool = False):
    m = re.search(r"\[([^\]]+)\]\{([^}]+)\}", t)
    if not m or t.count("[") != 1 or "{" in t[m.end():] or '"' in t:
        return None
    old, new = m.group(1).strip(), m.group(2).strip()
    if old.lower() == new.lower():
        return None
    # Phrase cues ("make it", "scratch that") are rarer in the generic list; give them 40%.
    cue = rng.choice(PHRASE_CUES) if phrase_only or rng.random() < 0.4 else rng.choice(CORRECTION_CUES)
    if cue in PHRASE_CUES:  # "noon, or actually make it one" / "noon, scratch that, one"
        inp = t[: m.start()] + f"{old}, {cue} {new}" + t[m.end():]
    elif rng.random() < 0.3:
        inp = t[: m.start()] + f"{old}, {cue}, {new}" + t[m.end():]
    else:
        inp = t[: m.start()] + f"{old}, {cue} {new}" + t[m.end():]
    return inp, t[: m.start()] + new + t[m.end():]


def list_pairs(line: str, rng: random.Random):
    try:
        obj = json.loads(line)
        lead, items = obj.get("lead", "").strip(), [i.strip().rstrip(".") for i in obj["items"]]
        lead = re.sub(r"\s+colon$", ":", lead)
    except (ValueError, KeyError, AttributeError, TypeError):
        return []
    if not 3 <= len(items) <= 6 or any(not i or '"' in i or len(i.split()) > 6 for i in items):
        return []
    items = [re.sub(r"^an (?=[^aeiouAEIOU])", "a ", i) for i in items]  # generator's "an bug"
    cap = [i[0].upper() + i[1:] for i in items]
    lower = [i[0].lower() + i[1:] if not i.split()[0].isupper() else i for i in items]
    target = "\n".join(f"{n + 1}. {i}" for n, i in enumerate(cap))
    if lead:
        head = lead.rstrip(":.")
        target = head + ("\n" if head.endswith("?") else ":\n") + target
    head = lead.rstrip(":.")
    spoken_lead = (head + (" " if head.endswith("?") else ". ")) if lead else ""
    style = rng.randrange(4)
    if style == 0:
        body = ", ".join(f"item {NUMBER_WORDS[n]} is {i}" for n, i in enumerate(lower))
    elif style == 1:
        body = " ".join(f"{ORDINALS[n].capitalize()}, {i}." for n, i in enumerate(lower))[:-1]
    elif style == 2:
        body = ", ".join(f"number {NUMBER_WORDS[n]}, {i}" for n, i in enumerate(lower))
    else:
        body = f"first {lower[0]}, " + ", ".join(f"then {i}" for i in lower[1:-1]) + f", and finally {lower[-1]}"
    body = body[0].upper() + body[1:]
    pairs = [(spoken_lead + body + ".", target)]
    # The same list dictated with no lead-in sentence.
    if lead and rng.random() < 0.35:
        bare = "\n".join(f"{n + 1}. {i}" for n, i in enumerate(cap))
        pairs.append((body + ".", bare))
    # Plain inline lists ("we need eggs, milk, and bread") stay as they are; the unchanged set
    # ("plain") has plenty of them.
    return pairs


def main():
    rng = random.Random(7)
    noise_rng = random.Random(9)
    phrase_rng = random.Random(10)
    half_rng = random.Random(12)
    rows = [json.loads(l) for l in (DATA / "raw.jsonl").open(encoding="utf-8")]
    # Round 3: quoting regenerated under Rule A, plus names that stay unquoted.
    if (DATA / "raw_r3.jsonl").exists():
        rows = [r for r in rows if r["skill"] != "mention"]
        for extra in sorted(DATA.glob("raw_r*.jsonl")):  # raw_r3.jsonl, raw_r3b.jsonl, raw_r4.jsonl, ...
            rows += [json.loads(l) for l in extra.open(encoding="utf-8")]
    seen, made, dropped = set(), {}, {}
    out = {"train": [], "test": []}
    for r in rows:
        skill, t = r["skill"], clean(r["text"])
        # Near-duplicates (same words, different punctuation or case) count once.
        key = re.sub(r"[^a-z0-9]", "", t.lower())
        if len(t) < 8 or key in seen:
            continue
        seen.add(key)
        if skill.startswith("list_"):  # JSON pieces skip clean(); normalise curly quotes here
            r = {**r, "text": r["text"].replace("’", "'").replace("‘", "'").replace("“", "").replace("”", "")}
        if skill == "names":  # names of things stay unquoted
            t = t.replace('"', "")
            pairs = [(t, t)]
        elif skill == "list_options":
            # The options are quoted by construction (they're values talked about as words), so the
            # introducing-phrase filter is skipped; identifiers like SUM still aren't quoted.
            s = options_sentence(r["text"], rng)
            if s and not any(re.fullmatch(r"[A-Z0-9_]{2,}", o) for o in QUOTE.findall(s)):
                s = re.sub(r'([.,;:])"', r'"\1', s)
                pairs = [(s.replace('"', ""), s)]
            else:
                pairs = []
        elif skill == "list_toldme":
            s = told_sentence(r["text"])
            pairs = [p for p in [speech_pair(s)] if p] if s else []
        elif skill in ("mention", "mention_v2"):
            # v2 round 2: half of the targeted sentences; all of them made "set ... to" and
            # "search for" too strong a trigger (numbers and function names got quoted).
            if skill == "mention_v2" and half_rng.random() < 0.5:
                continue
            skill = "mention"
            pairs = [p for p in [mention_pair(t)] if p]
        elif skill == "speech":
            # Both orders: '"Go," she said.' and the speaker-first 'She said, "Go."'.
            variants = [t] + [v for v in [speaker_first(t)] if v]
            pairs = [p for p in map(speech_pair, variants) if p]
        elif skill == "slot":
            pairs = [p for p in [slot_pair(t, rng)] if p]
            # v2: v1 missed "or actually make it one"; more phrase-cue corrections, from their own
            # generator so the v1 pairs don't shift.
            if pairs and phrase_rng.random() < 0.3:
                pairs += [p for p in [slot_pair(t, phrase_rng, phrase_only=True)] if p]
        elif skill in ("list", "list_articles"):
            pairs = list_pairs(r["text"], rng)
        else:  # plain, reported, cue_words, ordinal_words, inline_lists: unchanged
            ok = '"' not in t and not re.search(r"[\[\]{}]|^\s*[-*]|\n", t)
            pairs = [(t, t)] if ok else []
        # v2: a noisy copy of some pairs (asr_noise.py), marked "noisy". Drawn from its own
        # generator, so the clean pairs stay exactly as in v1.
        tagged = [(inp, target, False) for inp, target in pairs]
        for inp, target in pairs:
            if noise_rng.random() < NOISE_SHARE:
                extra = noisy(skill, inp, target, noise_rng)
                if extra:
                    tagged.append((*extra, True))
        for inp, target, is_noisy in tagged:
            if inp.strip() == "" or not check(inp, target):
                dropped[skill] = dropped.get(skill, 0) + 1
                continue
            kind = "same" if inp == target else skill
            label = kind + (" noisy" if is_noisy else "")
            made[label] = made.get(label, 0) + 1
            split = "test" if r["topic"] in TEST_TOPICS else "train"
            out[split].append({"skill": kind, "noisy": is_noisy, "input": inp, "output": target})
    # v2: real Parakeet transcripts of training dictations (tts_asr.py), already checked.
    asr = DATA / "asr_train.jsonl"
    if asr.exists():
        rows = [json.loads(l) for l in asr.open(encoding="utf-8")]
        # Edits only where Parakeet's punctuation can differ inside the formatting (lists, quoted
        # items), and with the same ending as the answer: otherwise the pair teaches tidying.
        def usable(r):
            if r["skill"] == "same" or r["skill"] in ("list", "list_articles"):
                return True
            if r["skill"] in ("mention", "list_options"):
                return r["input"][-1:] == r["output"][-1:]
            return False
        rows = [r for r in rows if usable(r)]
        out["train"] += rows
        made["asr transcripts"] = len(rows)
    for split, items in out.items():
        rng.shuffle(items)
        with (DATA / f"{split}.jsonl").open("w", encoding="utf-8") as f:
            for it in items:
                f.write(json.dumps(it, ensure_ascii=False) + "\n")
    print("pairs by kind:", made)
    print("dropped by the safety check:", dropped)
    print({k: len(v) for k, v in out.items()})


if __name__ == "__main__":
    main()
