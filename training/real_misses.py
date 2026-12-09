"""Real dictations the cleanup model got wrong in use (evaluation only, never trained on).
Category, Parakeet's transcript, expected output (None = unchanged).

Add new misses here as they happen, and do not write training data from them: they only stay a fair
test while nothing was built to match them. (The first one did shape v2's noise rules, so it shows
whether v2 fixed it, not how v2 does on unseen speech.)
"""

MISSES = [
    # Kevin's live test, 2026-12-09 (shaped v2's noise rules).
    ("quote", "It contains, is, is not, contains, and starts with.", 'It contains "is", "is not", "contains", and "starts with".'),
]
