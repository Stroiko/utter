import { useEffect, useRef, useState, type FormEvent } from "react";
import { dictionary, onDictionaryChanged, type DictionaryWord, type WordSource } from "../lib/api";

const SOURCE_LABEL: Record<WordSource, string> = {
  manual: "Added by you",
  history: "Fixed from history",
  correction: "Learned from a correction",
};

export function Dictionary() {
  const [words, setWords] = useState<DictionaryWord[] | null>(null);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const load = () => dictionary.list().then(setWords).catch((e) => setError(String(e)));
    load();
    const off = onDictionaryChanged(load);
    return () => {
      off.then((f) => f());
    };
  }, []);

  async function add(e: FormEvent) {
    e.preventDefault();
    const word = draft.trim();
    if (!word) return;
    try {
      setWords(await dictionary.add(word));
      setDraft("");
      setError(null);
    } catch (err) {
      setError(String(err));
    }
    input.current?.focus();
  }

  async function remove(word: string) {
    try {
      setWords(await dictionary.remove(word));
    } catch (err) {
      setError(String(err));
    }
  }

  return (
    <section className="page dictionary">
      <header className="page-head">
        <h1>Dictionary</h1>
        <p className="lead">
          Names and terms Utter should spell your way. Add a word and your next dictation listens for it.
        </p>
      </header>

      <form className="add-word" onSubmit={add}>
        <label htmlFor="new-word" className="visually-hidden">
          New word
        </label>
        <input
          id="new-word"
          ref={input}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          placeholder="Type a word, like Medusa"
          maxLength={60}
          autoComplete="off"
          spellCheck={false}
        />
        <button type="submit" disabled={!draft.trim()}>
          Add word
        </button>
      </form>
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}

      {words === null ? null : words.length === 0 ? (
        <div className="empty">
          <p className="empty-title">No words yet.</p>
          <p>
            Add the names, products and jargon that come out wrong. Utter favours them while it listens, so
            “reducibility” becomes “Medusa”.
          </p>
        </div>
      ) : (
        <>
          <p className="count">
            {words.length} {words.length === 1 ? "word" : "words"}
          </p>
          <ul className="word-list">
            {words.map((w) => (
              <li key={w.word}>
                <span className="word">{w.word}</span>
                <span className="source">{SOURCE_LABEL[w.source]}</span>
                <button className="remove" onClick={() => remove(w.word)} aria-label={`Remove ${w.word}`}>
                  Remove
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}
