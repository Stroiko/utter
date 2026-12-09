"""The safety check Utter runs on the cleanup model's output (to be mirrored in Rust).

The model may only add punctuation, quotation marks, capitals and list layout, and may only remove
words in two cases: spoken list cues ("item one is", "first", "second" ...) and a self-correction
the speaker made ("2, actually 3"). Anything else means the model reworded the dictation, and Utter
pastes the original instead. Every training pair must pass this check too.
"""

import re
import unicodedata

# The tokenizer below is a line-by-line port of guard.rs (strip_marker, ends_clause,
# words_with_starts), so both sides split words and sentences the same way.

# Titles, whose full stop comes before a name and doesn't end a sentence ("Dr. Smith").
TITLES = {"mr", "mrs", "ms", "dr", "prof"}
_DIGITS = "0123456789"
# Python's isspace() also counts these separators; Rust's is_whitespace() doesn't.
_NOT_RUST_SPACE = "\x1c\x1d\x1e\x1f"


def _is_alnum(c: str) -> bool:
    """Close to Rust's char::is_alphanumeric: letters and numbers, plus the combining vowel signs
    (Mn/Mc) that Unicode counts as alphabetic, as in "का"."""
    return c.isalnum() or unicodedata.category(c) in ("Mn", "Mc")


def _strip_marker(line: str) -> tuple[str, bool]:
    """A leading list marker: "1." "1)" "-" "*" "•", followed by a space."""
    i = 0
    while i < len(line) and line[i].isspace() and line[i] not in _NOT_RUST_SPACE:
        i += 1
    t = line[i:]
    digits = len(t) - len(t.lstrip("0123456789"))
    if digits:
        rest = t[digits:]
        for m in (". ", ") "):
            if rest.startswith(m):
                return rest[len(m):], True
    for m in ("- ", "* ", "• "):
        if t.startswith(m):
            return t[len(m):], True
    return line, False


def _ends_clause(chars: list[str], i: int, prev: str | None) -> bool:
    c = chars[i]
    if c in "。！？!?;…":
        return True
    if c in ".:":
        in_number = i > 0 and chars[i - 1] in _DIGITS and i + 1 < len(chars) and chars[i + 1] in _DIGITS
        title = c == "." and prev in TITLES
        return not in_number and not title
    return False


def _lines(text: str) -> list[str]:
    """Like Rust's str::lines: split on \\n only, dropping a trailing \\r."""
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    return [l[:-1] if l.endswith("\r") else l for l in lines]


def _words_with_starts(text: str) -> list[tuple[str, bool]]:
    out = []
    for line in _lines(text):
        line, _ = _strip_marker(line)
        sentence_start, cur, cur_start = True, "", False
        chars = ["'" if c in "’‘" else c for c in line]
        for i, c in enumerate(chars):
            inner_apostrophe = c == "'" and cur != "" and i + 1 < len(chars) and _is_alnum(chars[i + 1])
            if _is_alnum(c) or inner_apostrophe:
                if cur == "":
                    cur_start, sentence_start = sentence_start, False
                cur += c.lower()
            else:
                prev = None
                if cur:
                    prev = cur
                    out.append((cur, cur_start))
                    cur = ""
                if _ends_clause(chars, i, prev):
                    sentence_start = True
        if cur:
            out.append((cur, cur_start))
    return out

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
    """Lowercase words, ignoring punctuation and list markers ("don't" stays one word)."""
    return [w for w, _ in _words_with_starts(text)]


CORRECTION_CUES = [["actually"], ["no"], ["i", "mean"], ["sorry"], ["wait"], ["or", "rather"],
                   ["scratch", "that"], ["make", "it"], ["make", "that"], ["sorry", "i", "meant"], ["no", "i", "meant"]]
# After a sentence-opening pronoun, only these explicit cues mark a restart ("I said no, I stand by
# it" is not a correction).
PRONOUN_RESTART_CUES = [["sorry", "i", "meant"], ["no", "i", "meant"], ["or", "rather"], ["scratch", "that"]]
PRONOUNS = {"i", "we", "you", "he", "she", "they", "it", "this", "that", "there", "i'm", "we're", "you're",
            "he's", "she's", "they're", "it's", "i'll", "we'll", "i've", "we've"}


def _sentence_starts(text: str) -> list[bool]:
    """For each word of words(text): does it start a sentence (or a line)?"""
    return [s for _, s in _words_with_starts(text)]


def _list_item_starts(text: str) -> list[int]:
    starts, n = [], 0
    for line in _lines(text):
        rest, marker = _strip_marker(line)
        count = len(words(rest))
        if marker and count:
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
                and any(len(run) > len(c) and run[-len(c):] == c
                        for c in (PRONOUN_RESTART_CUES if starts[start] and wi[start] in PRONOUNS else CORRECTION_CUES))):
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
    assert not check('I said "no." I will appeal.', "I will appeal.")
    assert not check("I said no。I will appeal。", "I will appeal。")
    assert not check("I can wait; I have all afternoon.", "I have all afternoon.")
    assert check("Send it to Dr. Smith, no, I mean Dr. Jones.", "Send it to Dr. Jones.")
    assert check("Meet at 2.5, actually 3.", "Meet at 3.")
    assert check("Meet at 2:30, actually 3:00.", "Meet at 3:00.")
    assert not check("İstanbul", "I stanbul")
    assert check("Let us meet at 2 actually 3.", "Let us meet at 3.")
    assert not check("I said no!I will appeal.", "I will appeal.")
    assert not check("I can wait;I have all afternoon.", "I have all afternoon.")
    assert not check("We moved to Main St. Actually, we still own the old house.", "We still own the old house.")
    assert not check("We bought tape, etc. I mean it.", "We bought it.")
    assert not check("का", "क")  # a vowel sign is part of its word, as in Rust
    assert not check("I said no.\x1cI will appeal.", "I will appeal.")
    assert check("I said it, or rather, I implied it.", "I implied it.")
    assert not check("I said no, I stand by my decision.", "I stand by my decision.")
    assert not check("I am sorry, I can't come.", "I can't come.")
    assert check("The cat, I mean the dog, sat on the mat.", "The dog sat on the mat.")
    print("guard ok")
