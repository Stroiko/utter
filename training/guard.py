"""The safety check Utter runs on the cleanup model's output (to be mirrored in Rust).

The model may only add punctuation, quotation marks, capitals and list layout, and may only remove
words in two cases: spoken list cues ("item one is", "first", "second" ...) and a self-correction
the speaker made ("2, actually 3"). Anything else means the model reworded the dictation, and Utter
pastes the original instead. Every training pair must pass this check too.
"""

import re

# List markers the model may add at the start of a line: "1." / "1)" / "-" / "*".
_MARKER = re.compile(r"^\s*(?:\d+[.)]|[-*•])\s+", re.M)
# Any letters or digits, in any script, like Rust's char::is_alphanumeric (\w without "_").
_WORD = re.compile(r"[^\W_]+(?:'[^\W_]+)*")

# Words a spoken list cue can consist of; dropping only these is allowed.
LIST_CUE_WORDS = {
    # Not "the"/"a": list items keep their small words ("The launch date", "A first aid kit").
    "item", "number", "point", "step", "is", "are", "and", "then", "next", "also", "finally",
    "lastly", "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
    "tenth", "firstly", "secondly", "thirdly", "one", "two", "three", "four", "five", "six", "seven",
    "eight", "nine", "ten",
}
# Phrases that signal a self-correction.
CORRECTION_CUE = re.compile(r"\b(actually|no|i mean|sorry|wait|or rather|scratch that|make it|make that)\b", re.I)
MAX_CORRECTION_DROP = 8


def words(text: str) -> list[str]:
    text = text.replace("’", "'").replace("‘", "'")
    text = _MARKER.sub(" ", text)
    return _WORD.findall(text.lower())


def _dropped(small: list[str], big: list[str]) -> list[str] | None:
    """Words removed from `big` to get `small`, or None if `small` isn't `big` with words removed."""
    out, i = [], 0
    for w in big:
        if i < len(small) and small[i] == w:
            i += 1
        else:
            out.append(w)
    return out if i == len(small) else None


CORRECTION_CUES = [["actually"], ["no"], ["i", "mean"], ["sorry"], ["wait"], ["or", "rather"],
                   ["scratch", "that"], ["make", "it"], ["make", "that"], ["sorry", "i", "meant"], ["no", "i", "meant"]]


_LINE_MARKER = re.compile(r"^\s*(?:\d+[.)]|[-*•])\s+")


def _sentence_starts(text: str) -> list[bool]:
    """For each word of words(text): does it start a sentence (or a line)?"""
    flags = []
    for line in text.replace("’", "'").replace("‘", "'").splitlines():
        line = _LINE_MARKER.sub("", line)
        start = True
        for m in re.finditer(_WORD.pattern + r"|[.!?]", line.lower()):
            if m.group(0) in ".!?":
                start = True
            else:
                flags.append(start)
                start = False
    return flags


def _list_item_starts(text: str) -> list[int]:
    starts, n = [], 0
    for line in text.splitlines():
        count = len(words(_LINE_MARKER.sub("", line)))
        if _LINE_MARKER.match(line) and count:
            starts.append(n)
        n += count
    return starts


def _is_spoken_list(wi: list[str], wo: list[str], out: str) -> bool:
    """Only list cues were dropped, each right before a list item ("item two is milk" -> "2. Milk")."""
    starts = set(_list_item_starts(out))
    if len(starts) < 2 or len(wi) <= len(wo):
        return False
    # Every way of pairing the words up ("Third, third party" can drop either "third").
    n, m = len(wi), len(wo)
    can = [[False] * (m + 1) for _ in range(n + 1)]
    can[n][m] = True
    for i in range(n - 1, -1, -1):
        for j in range(m, -1, -1):
            keep = j < m and wi[i] == wo[j] and can[i + 1][j + 1]
            drop = wi[i] in LIST_CUE_WORDS and j in starts and can[i + 1][j]
            can[i][j] = keep or drop
    return can[0][0]


def _is_correction(wi: list[str], starts: list[bool], wo: list[str]) -> bool:
    """One run of at most 8 words ending in a correction cue, with words after it; at a sentence
    start only when the next word repeats the run's first ("the cat, sorry, I meant the dog").
    The run and the word after it stay in one sentence."""
    gone = len(wi) - len(wo)
    if not 0 < gone <= MAX_CORRECTION_DROP:
        return False
    for start in range(len(wi) - gone + 1):
        run = wi[start:start + gone]
        after = start + gone < len(wi)
        same_slot = after and wi[start] == wi[start + gone]
        one_sentence = not any(starts[start + 1:start + gone]) and not (after and starts[start + gone])
        if ((not starts[start] or same_slot) and one_sentence and after and wi[:start] + wi[start + gone:] == wo
                and any(len(run) > len(c) and run[-len(c):] == c for c in CORRECTION_CUES)):
            return True
    return False


def check(inp: str, out: str) -> bool:
    """Same rules as Utter's Rust check (src-tauri/src/formatting/guard.rs)."""
    wi, wo = words(inp), words(out)
    if wi == wo:
        return True
    return _is_spoken_list(wi, wo, out) or _is_correction(wi, _sentence_starts(inp), wo)


if __name__ == "__main__":
    assert check("It contains is, is not.", 'It contains "is", "is not".')
    assert check("Let's meet at 2, actually 3.", "Let's meet at 3.")
    assert not check("Reply with stop to unsubscribe.", "Stop to unsubscribe.")
    assert check("Item one is eggs, item two is milk, item three is bread.", "1. Eggs\n2. Milk\n3. Bread")
    assert not check("We need eggs and milk.", "We need eggs, milk and bread.")
    assert not check("My manager told me take the day off.", "My manager told me to take the day off.")
    assert not check("We need eggs and milk.", "We need eggs milk.")
    assert not check("I have no idea why the build failed today.", "I have no idea.")
    assert not check("Actually, the build failed today.", "The build failed today.")
    assert check("The cat, sorry, I meant the dog sat on the mat.", "The dog sat on the mat.")
    assert check("Send it to Tom, no, I meant Sarah.", "Send it to Sarah.")
    assert not check("I said no. I will appeal.", "I will appeal.")
    assert not check("I told him what I meant to say about the budget.", "I told him about the budget.")
    assert not check("Send it to 李.", "Send it to 王.")  # names in any script are words
    assert not check("Álex said no. Àlex will appeal.", "Àlex will appeal.")
    assert not check("I'm sorry, I can't come tonight.", "I can't come tonight.")
    assert not check("Sorry, I meant to call you.", "To call you.")
    assert not check("Tom, sorry, Sarah is coming.", "Sarah is coming.")
    assert check("The file is in the docs folder, wait, the assets folder.", "The file is in the assets folder.")
    assert check("Call me at noon, or actually make it one.", "Call me at one.")
    assert not check("Number one, buy two cartons of milk. Number two, call three suppliers.", "1. Buy cartons of milk\n2. Call suppliers")
    assert not check("I'm sorry, I can't come tonight.", "I can't come tonight.")
    assert not check("The answer is no. We'll decline.", "We'll decline.")
    assert check("First, sunscreen, then a hat, and finally water.", "1. Sunscreen\n2. A hat\n3. Water")
    print("guard ok")
