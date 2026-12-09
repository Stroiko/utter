import { useEffect, useRef, useState, type FormEvent } from "react";
import { snippets, type Snippet } from "../lib/api";
import { SnippetEditor } from "./SnippetEditor";

interface Props {
  /** null: a new snippet. */
  snippet: Snippet | null;
  onClose(): void;
  onSaved(list: Snippet[]): void;
}

/** Add or edit a snippet: what you say, and the text it expands into. */
export function SnippetDialog({ snippet, onClose, onSaved }: Props) {
  const [trigger, setTrigger] = useState(snippet?.trigger ?? "");
  const [doc, setDoc] = useState<unknown>(snippet?.doc ?? null);
  const [empty, setEmpty] = useState(!snippet);
  const [error, setError] = useState<string | null>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    dialog.current?.showModal();
    input.current?.focus();
  }, []);

  async function save(e: FormEvent) {
    e.preventDefault();
    if (!trigger.trim() || empty) return;
    try {
      onSaved(snippet ? await snippets.update(snippet.id, trigger, doc) : await snippets.add(trigger, doc));
      onClose();
    } catch (err) {
      setError(String(err));
    }
  }

  return (
    <dialog ref={dialog} className="dialog snippet-dialog" onClose={onClose} aria-labelledby="snippet-title">
      <form onSubmit={save}>
        <h2 id="snippet-title">{snippet ? "Edit snippet" : "New snippet"}</h2>
        <label htmlFor="snippet-trigger">Snippet</label>
        <input
          id="snippet-trigger"
          ref={input}
          className="dialog-input"
          data-testid="snippet-trigger"
          value={trigger}
          onChange={(e) => setTrigger(e.target.value)}
          maxLength={60}
          autoComplete="off"
          spellCheck={false}
        />
        <p className="dialog-note">
          Pick a distinctive phrase, like “my email signature”, not a common word like “thanks”.
        </p>
        <p className="dialog-label">Expansion</p>
        <SnippetEditor
          initial={snippet?.doc ?? null}
          onChange={(next, isEmpty) => {
            setDoc(next);
            setEmpty(isEmpty);
          }}
        />
        {error && (
          <p className="form-error" role="alert" data-testid="snippet-error">
            {error}
          </p>
        )}
        <div className="dialog-actions">
          <button type="button" className="btn-quiet" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="btn-honey" data-testid="snippet-save" disabled={!trigger.trim() || empty}>
            {snippet ? "Save changes" : "Add snippet"}
          </button>
        </div>
      </form>
    </dialog>
  );
}
