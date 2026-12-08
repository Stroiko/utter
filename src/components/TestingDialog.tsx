import { useEffect, useRef, useState, type FormEvent } from "react";
import { history, type HistoryEntry } from "../lib/api";

interface Props {
  entry: HistoryEntry;
  onSaved: (entry: HistoryEntry) => void;
  onClose: () => void;
}

/** "Use for testing": the user types exactly what they said, which becomes the clip's reference. */
export function TestingDialog({ entry, onSaved, onClose }: Props) {
  const [reference, setReference] = useState(entry.corrected ?? entry.text);
  const [error, setError] = useState<string | null>(null);
  const dialog = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    dialog.current?.showModal();
  }, []);

  async function save(e: FormEvent) {
    e.preventDefault();
    try {
      onSaved(await history.setTesting(entry.id, true, reference));
      onClose();
    } catch (err) {
      setError(String(err));
    }
  }

  return (
    <dialog ref={dialog} className="dialog" onClose={onClose} aria-labelledby="testing-title">
      <form onSubmit={save}>
        <h2 id="testing-title">Use for testing</h2>
        <label htmlFor="testing-reference">Type exactly what you said</label>
        <textarea
          id="testing-reference"
          value={reference}
          onChange={(e) => setReference(e.target.value)}
          rows={4}
          autoFocus
          spellCheck={false}
        />
        <p className="dialog-note">
          Kept on this PC for your accuracy checks. Not deleted after 7 days until you unmark it.
        </p>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <div className="dialog-actions">
          <button type="button" className="btn-quiet" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="btn-honey" disabled={!reference.trim()}>
            Save test clip
          </button>
        </div>
      </form>
    </dialog>
  );
}
