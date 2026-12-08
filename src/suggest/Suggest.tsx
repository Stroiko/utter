import { useEffect, useState } from "react";
import { onSuggestion, suggestions, type Suggestion } from "../lib/api";

/** The small "Add this word?" prompt, shown bottom-right after a verified correction. */
export function Suggest() {
  const [s, setS] = useState<Suggestion | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    suggestions.current().then((cur) => cur && setS(cur));
    const off = onSuggestion((next) => {
      setS(next);
      setError(null);
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  if (!s) return null;

  async function add() {
    if (!s) return;
    try {
      await suggestions.accept(s.id);
      setS(null);
    } catch (e) {
      setError(String(e));
    }
  }

  function notNow() {
    if (!s) return;
    suggestions.dismiss(s.id);
    setS(null);
  }

  return (
    <div className="suggest" role="dialog" aria-label="Add a word to your dictionary">
      <div className="suggest-text">
        <p className="suggest-title">
          Add <strong>{s.to}</strong> to your dictionary?
        </p>
        <p className="suggest-detail">{error ?? `You changed “${s.from}” to “${s.to}”.`}</p>
      </div>
      <div className="suggest-actions">
        <button type="button" className="suggest-add" onClick={add}>
          Add
        </button>
        <button type="button" className="suggest-dismiss" onClick={notNow}>
          Not now
        </button>
      </div>
    </div>
  );
}
