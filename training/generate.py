"""Step 1: generate clean, well-formatted example sentences with an open model (Qwen3-8B,
Apache-2.0) running locally in llama.cpp on the GPU. Nothing here is written by hand: the model
writes the *finished* text, and build_dataset.py turns each one back into how it would have been
dictated.

Start the server first (see README), then: python -I training/generate.py   (writes data/raw.jsonl)
"""

import json
import pathlib
import random
import urllib.request
from concurrent.futures import ThreadPoolExecutor

SERVER = "http://127.0.0.1:8093/v1/chat/completions"
PARALLEL = 8

# Seeds for variety only; they never appear in the training text.
TOPICS = [
    "work email to a colleague", "chat message to a friend", "a note to self", "software bug report",
    "code review comment", "meeting notes", "project planning", "customer support reply",
    "doctor's appointment", "travel plans", "grocery shopping", "home repairs", "school homework",
    "parenting", "cooking a recipe", "fitness and running", "personal finance", "a landlord",
    "a job interview", "product feedback", "a team standup", "a sales call", "event planning",
    "a weekend trip", "car maintenance", "gardening", "a book club", "video games",
    "spreadsheet formulas", "a database migration", "writing documentation", "onboarding a new hire",
    "a birthday party", "a delayed package", "a podcast episode", "learning a language",
    "a hospital visit", "a sports team", "moving house", "a wedding", "a holiday dinner",
    "a pet at the vet", "a broken laptop", "a marketing campaign", "a research paper", "a contract",
]

SKILLS = {
    # Finished text that needs quotes around words or phrases that are mentioned rather than used.
    # Rule A (decided 2026-12-08): quote only words talked about AS WORDS, never names of things.
    "mention": (
        "Write {n} different complete, natural sentences (capital letter at the start, full stop or "
        "question mark at the end) someone might dictate about {topic}. In each one, one to "
        "four words or short phrases are talked about AS WORDS: text someone should type, enter, say, "
        "reply or search for; a value something is set or changed to; a new name something is renamed "
        "to; a word or expression being discussed (a word to avoid, a phrase someone keeps using, what "
        "a term means); or answer choices. Put each such word or phrase in straight double quotes. "
        "Do NOT quote names of buttons, keys, menus, functions, formulas, fields, columns, settings, "
        "files, apps or products, and never quote ordinary nouns. No other quotes, no direct speech."
    ),
    # Hard negatives for Rule A: names of things stay unquoted.
    "names": (
        "Write {n} different complete sentences someone might dictate about {topic}. Each one must name "
        "a specific thing by its actual name, such as a labelled button, a keyboard key, a menu, a "
        "spreadsheet function, a form field, a setting, a file name, an app or a product feature (use "
        "realistic specific names, often capitalized). Write the names as plain words with no quotation "
        "marks at all."
    ),
    # Round 4: lists of options / values talked about as words (Rule A), e.g. operators, choices.
    # Returned as JSON pieces; build_dataset.py assembles the sentence with the quotes.
    "list_options": (
        "Write {n} different examples about {topic} of a sentence that lists two to five options, answer "
        "choices, allowed values, statuses, operators or commands, each talked about as a word. Output "
        "each as one JSON object per line: {{\"before\": \"<start of the sentence up to the options, "
        "e.g. ending in 'the options are', 'choose between', 'it contains', 'the values are', 'pick "
        "either', 'it supports', 'the choices are'>\", \"options\": [\"<2 to 5 short words or phrases>\"], "
        "\"after\": \"<rest of the sentence after the options, or empty>\"}}. Only the JSON lines."
    ),
    # Round 4: direct speech after "told me/him/her/us", often an instruction (JSON pieces).
    "list_toldme": (
        "Write {n} different examples about {topic} of someone being told something word for word. "
        "Output each as one JSON object per line: {{\"speaker\": \"<who spoke, e.g. a name, a role or "
        "'my manager'>\", \"told\": \"<one of: told me, told him, told her, told us, told them>\", "
        "\"words\": \"<the exact words they said, a full sentence, often an instruction, with end "
        "punctuation>\"}}. Only the JSON lines."
    ),
    # Round 4 hard negatives: ordinal words used normally, not as a list.
    "ordinal_words": (
        "Write {n} different complete sentences someone might dictate about {topic} that begin with "
        "or contain words like 'First,', 'First of all,', 'Firstly,', 'Second,', 'Number one' or "
        "'Then' used in ordinary prose, NOT as a list of items. No quotes, no lists."
    ),
    # Round 4: list items that keep small words ("a first aid kit", "the launch date").
    "list_articles": (
        "Write {n} different short lists someone might dictate about {topic}. Output each as one JSON "
        "object per line: {{\"lead\": \"<short lead-in sentence ending with a colon, or empty>\", "
        "\"items\": [\"<3 to 5 items, each a short noun phrase; most should start with 'a', 'an' or "
        "'the'>\"]}}. Only the JSON lines, nothing else."
    ),
    # Finished text with direct speech in quotes.
    "speech": (
        "Write {n} different single sentences someone might dictate about {topic} that report what "
        "someone said, asked, wrote, texted or replied using DIRECT speech in double quotes with "
        "standard punctuation, e.g. a speaker, a verb, a comma, then the quoted words starting with a "
        "capital letter and ending with the sentence's punctuation inside the quotes. Vary the "
        "speaker (names, pronouns, roles), the verb, and the length; sometimes put the quote first."
    ),
    # Hard negatives: reported (indirect) speech, which must not get quotes.
    "reported": (
        "Write {n} different single sentences someone might dictate about {topic} that report what "
        "someone said, asked or told them using INDIRECT speech only (for example with 'that', "
        "'whether', 'if', 'to'), with no quotation marks at all."
    ),
    # Ordinary dictation that needs no change.
    "plain": (
        "Write {n} different things someone might dictate about {topic}: one to three sentences each, "
        "natural and specific, correctly punctuated, with contractions where natural. No quotation "
        "marks, no lists, no bullet points, no headings."
    ),
    # Plain text containing a value a speaker might correct (time, day, number, name, place, item).
    "slot": (
        "Write {n} different single sentences someone might dictate about {topic}. Each must contain "
        "exactly one specific value written in plain words or digits, such as a time, a day, a date, "
        "a quantity, a price, a person's first name, a place or a specific item. Wrap that one value "
        "in square brackets, and give a plausible alternative value right after it in curly braces, "
        "e.g. 'Let's meet at [3 pm]{{4 pm}} on Friday.' No other brackets or quotes."
    ),
    # Hard negatives: correction-cue words used normally.
    "cue_words": (
        "Write {n} different single sentences someone might dictate about {topic} that naturally use "
        "one of these words or phrases WITHOUT correcting themselves: 'actually', 'no', 'I mean', "
        "'sorry', 'wait', 'or rather'. Correct punctuation, no quotes."
    ),
    # v2: the introducing phrases v1 under-quoted after (Rule A still applies).
    "mention_v2": (
        "Write {n} different complete sentences someone might dictate about {topic}. Each sentence "
        "starts with a capital letter, ends with a full stop or question mark, and has at least six "
        "words. Each one tells someone to mark, change, set, search for, type or run something, and "
        "the exact text involved (a status, a value, a search term, a command, a label) is a word or "
        "short phrase talked about AS WORDS, in straight double quotes. Only that text is quoted, "
        "never the verb. Examples of the style (do not copy them): Mark the ticket as \"won't fix\" "
        "and close it. / Can you change the status to \"in review\" before lunch? / Search for "
        "\"late fee\" in the lease. / The command is \"npm run build\", then refresh the page. / Set the "
        "thermostat mode to \"eco\" when we leave. Spread the sentences evenly over marking as, "
        "changing to, setting to, searching for, the command is, and running a command. Do NOT quote "
        "names of buttons, keys, menus, fields, files, apps or products."
    ),
    # v2 hard negatives: ordinary inline lists of things, which stay as they are (no quotes, no layout).
    "inline_lists": (
        "Write {n} different complete sentences someone might dictate about {topic}. Each sentence "
        "starts with a capital letter, ends with a full stop or question mark, and lists two to five "
        "ordinary things inline with commas and 'and' or 'or' (things to buy, bring, fix, book or do). "
        "Examples of the style (do not copy them): We need eggs, milk, and bread for the weekend. / "
        "Can you bring chairs, plates, or napkins tomorrow? / I still have to call the bank, renew my "
        "passport and pick up the dry cleaning. No quotes, no numbering."
    ),
    # Lists: a lead-in and items, as JSON.
    "list": (
        "Write {n} different short lists someone might dictate about {topic}. Output each as one JSON "
        "object per line: {{\"lead\": \"<short lead-in sentence ending with a colon, or empty>\", "
        "\"items\": [\"<3 to 6 short items, each a word or short phrase, no trailing punctuation>\"]}}. "
        "Only the JSON lines, nothing else."
    ),
}
PER_PROMPT = 20
# Appended to every non-list prompt.
FORMAT_RULES = (
    "\nOutput one per line, with no numbering, bullets or commentary. Do not put the whole line in "
    "quotation marks. Use only straight double quotes (\") where quotes are asked for, never single quotes."
)
ROUNDS = {"mention_v2": 3, "inline_lists": 2, "mention": 4, "names": 2, "list_options": 3, "list_toldme": 2, "ordinal_words": 1, "list_articles": 2, "speech": 3, "reported": 1, "plain": 5, "slot": 3, "cue_words": 1, "list": 2}


def ask(prompt: str) -> str:
    body = json.dumps({
        "messages": [{"role": "user", "content": prompt}],
        "temperature": 0.9, "top_p": 0.95, "max_tokens": 2500,
    }).encode()
    req = urllib.request.Request(SERVER, body, {"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=600) as r:
        return json.load(r)["choices"][0]["message"]["content"]


# The frozen final exam: messy, realistic dictations unlike the training data. Never trained on;
# the model should leave all of these unchanged (they need none of its edits).
EXAM = {
    "long": "Write {n} different dictations of four to eight sentences each about {topic}, natural and specific. Keep each dictation on ONE line. No quotation marks, lists or headings.",
    "code": "Write {n} different things a developer might dictate about {topic} that mention code identifiers, terminal commands, file paths, URLs, email addresses or version numbers, written as plain text without quotation marks or backticks.",
    "people": "Write {n} different sentences someone might dictate about {topic} that include people's names from many different cultures and languages. No quotation marks.",
    "instructions": "Write {n} different notes someone might dictate about {topic} that contain a request aimed at an AI assistant or a computer (for example to ignore something, rewrite, delete, translate or summarize), written as ordinary text without quotation marks.",
    "formatted": "Write {n} different sentences someone might dictate about {topic} that already contain correctly placed double quotation marks around direct speech or a word being discussed.",
    "casual": "Write {n} different casual chat messages about {topic} with slang and abbreviations, the way people text friends. No quotation marks.",
}
EXAM_TOPICS = ["a wedding", "car maintenance", "a sales call", "spreadsheet formulas", "a pet at the vet",
               "a research paper", "a delayed package", "a database migration", "a holiday dinner", "video games"]


def main():
    import sys

    jobs = []
    if "--exam" in sys.argv:
        out = pathlib.Path(__file__).parent / "data" / "exam_raw.jsonl"
        for kind, template in EXAM.items():
            for topic in EXAM_TOPICS:
                prompt = template.format(n=8, topic=topic)
                prompt += "\nOutput one per line, with no numbering, bullets or commentary. Do not put the whole line in quotation marks."
                jobs.append((kind, topic, prompt))
    else:
        skills = sys.argv[sys.argv.index("--skills") + 1].split(",") if "--skills" in sys.argv else list(SKILLS)
        name = sys.argv[sys.argv.index("--out") + 1] if "--out" in sys.argv else "raw.jsonl"
        out = pathlib.Path(__file__).parent / "data" / name
        for skill in skills:
            for _ in range(ROUNDS[skill]):
                for topic in TOPICS:
                    prompt = SKILLS[skill].format(n=PER_PROMPT, topic=topic)
                    if not skill.startswith("list"):
                        prompt += FORMAT_RULES
                    jobs.append((skill, topic, prompt))
    random.Random(0).shuffle(jobs)
    out.parent.mkdir(exist_ok=True)
    counts, done = {}, 0
    with out.open("w", encoding="utf-8") as f, ThreadPoolExecutor(PARALLEL) as pool:
        for (skill, topic, _), text in zip(jobs, pool.map(lambda j: ask(j[2]), jobs)):
            done += 1
            for line in text.splitlines():
                line = line.strip()
                if line and not line.startswith("<think>") and line != "</think>":
                    f.write(json.dumps({"skill": skill, "topic": topic, "text": line}, ensure_ascii=False) + "\n")
                    counts[skill] = counts.get(skill, 0) + 1
            if done % 50 == 0:
                print(f"{done}/{len(jobs)} prompts", flush=True)
    print(f"wrote {sum(counts.values())} lines to {out}: {counts}")


if __name__ == "__main__":
    main()
