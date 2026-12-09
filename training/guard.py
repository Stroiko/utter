"""The safety check Utter runs on the cleanup model's output (to be mirrored in Rust).

The model may only add punctuation, quotation marks, capitals and list layout, and may only remove
words in two cases: spoken list cues ("item one is", "first", "second" ...) and a self-correction
the speaker made ("2, actually 3"). Anything else means the model reworded the dictation, and Utter
pastes the original instead. Every training pair must pass this check too.
"""

import re

# List markers the model may add at the start of a line: "1." / "1)" / "-" / "*".
_MARKER = re.compile(r"^\s*(?:\d+[.)]|[-*•])\s+", re.M)
_WORD = re.compile(r"[a-z0-9]+(?:'[a-z0-9]+)*")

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


def check(inp: str, out: str) -> bool:
    wi, wo = words(inp), words(out)
    if wi == wo:
        return True
    dropped = _dropped(wo, wi)
    if not dropped:
        return False
    if all(w in LIST_CUE_WORDS for w in dropped):
        return True
    return bool(CORRECTION_CUE.search(inp)) and len(dropped) <= MAX_CORRECTION_DROP


if __name__ == "__main__":
    assert check("It contains is, is not.", 'It contains "is", "is not".')
    assert check("Let's meet at 2, actually 3.", "Let's meet at 3.")
    assert not check("Reply with stop to unsubscribe.", "Stop to unsubscribe.")
    assert check("Item one is eggs, item two is milk, item three is bread.", "1. Eggs\n2. Milk\n3. Bread")
    assert not check("We need eggs and milk.", "We need eggs, milk and bread.")
    assert not check("My manager told me take the day off.", "My manager told me to take the day off.")
    print("guard ok")
