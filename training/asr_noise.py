"""Makes dictated inputs look like real speech-recognition output (v2).

v1 learned from tidy inputs and froze on Parakeet's punctuation, e.g. "It contains, is, is not,
contains, and starts with." (a comma after the word that introduces the quoted words). This adds
that kind of noise to a copy of the training pairs:

- edits: the input gets noisy, the target stays clean (the model learns to format messy input);
- unchanged examples: input and target get the SAME noise (the model must not learn to repair
  punctuation in general; it only formats).

The words never change, so every noisy pair still passes the guard.

Run the self-test: python -I training/asr_noise.py
"""

import random
import re


def cue_comma(inp: str, target: str):
    """A comma after the introducing word: 'It contains is, is not' -> 'It contains, is, is not'.

    The first quoted span in the target marks where the mentioned words start in the input."""
    q = target.find('"')
    # Only before two or more mentioned items: that's where a speaker pauses ("It contains, is, ...").
    if q <= 0 or target.count('"') < 4:
        return None
    prefix = inp[:q].rstrip()
    if not prefix or prefix[-1] in ",.:;?!" or inp[:q] != target[:q]:
        return None
    return prefix + "," + inp[len(prefix):]


def drop_commas(text: str, rng: random.Random, p: float):
    """Drops each ', ' with probability p."""
    out = re.sub(r",(?= )", lambda m: "" if rng.random() < p else ",", text)
    return out if out != text else None


def pause_comma(text: str, rng: random.Random):
    """One extra comma after a word in the middle, where a speaker might pause."""
    spots = [m.end() for m in re.finditer(r"[A-Za-z]{3,}(?= [A-Za-z])", text)]
    spots = spots[1:-1]  # not right after the first word, not before the last
    if not spots:
        return None
    i = rng.choice(spots)
    return text[:i] + "," + text[i:]


def drop_item_commas(target: str, rng: random.Random, p: float):
    """The dictated input with some commas between quoted items dropped: built from the target
    ('"is", "is not"' -> 'is is not'), so only the commas that formatting puts back can go."""
    out = re.sub(r'",(?= (?:and |or )?")',lambda m: '"' if rng.random() < p else '",', target)
    return out.replace('"', "") if out != target else None


def noisy(skill: str, inp: str, target: str, rng: random.Random):
    """A noisy (input, target) copy of a pair, or None when no noise applies.

    Edits only get noise where the formatting happens (the comma before quoted items, commas
    between items, a spoken list), so the model learns to format messy input without learning to
    tidy punctuation elsewhere. Unchanged examples get noise anywhere, on both sides."""
    if "\n" in inp:
        return None
    same = inp == target
    roll = rng.random()
    if same:
        if roll < 0.4:
            new = drop_commas(inp, rng, 0.6)
        elif roll < 0.7:
            new = pause_comma(inp, rng)
        else:  # casual dictation often has no final full stop
            new = inp[:-1] if inp[-1:] == "." and inp.count(".") == 1 else None
        return (new, new) if new and new != inp else None
    if skill in ("mention", "list_options"):
        new = cue_comma(inp, target) if roll < 0.5 else drop_item_commas(target, rng, 0.4)
    elif skill in ("list", "list_articles"):  # every comma in a spoken list is formatting
        new = drop_commas(inp, rng, 0.6)
    else:
        return None
    return (new, target) if new and new != inp else None


def _self_test():
    rng = random.Random(0)
    inp = "It contains is, is not, contains, and starts with."
    tgt = 'It contains "is", "is not", "contains", and "starts with".'
    assert cue_comma(inp, tgt) == "It contains, is, is not, contains, and starts with."
    assert cue_comma("Type yes to confirm.", 'Type "yes" to confirm.') is None
    assert cue_comma("no quotes here", "no quotes here") is None
    assert drop_commas("a, b, c", random.Random(1), 1.0) == "a b c"
    assert drop_commas("no commas", rng, 1.0) is None
    s = pause_comma("We should move the meeting to Thursday.", random.Random(2))
    assert s and s.count(",") == 1 and s.replace(",", "") == "We should move the meeting to Thursday."
    assert drop_item_commas(tgt, random.Random(0), 1.0) == "It contains is is not contains and starts with."
    assert noisy("speech", "She said hi.", 'She said, "Hi."', rng) is None  # no noise outside formatting
    # Unchanged examples keep input == target; edits keep the clean target.
    for seed in range(200):
        r = random.Random(seed)
        out = noisy("same", "Well, we can meet later, I think.", "Well, we can meet later, I think.", r)
        assert out is None or out[0] == out[1]
        out = noisy("mention", inp, tgt, random.Random(seed))
        assert out is None or (out[1] == tgt and out[0] != inp)
    print("asr_noise self-test passed")


if __name__ == "__main__":
    _self_test()
