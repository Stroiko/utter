import { useEffect, useState } from "react";
import { snippets, type Snippet } from "../lib/api";
import { SnippetDialog } from "../components/SnippetDialog";

export function Snippets() {
  const [list, setList] = useState<Snippet[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** The dialog: "new", a snippet being edited, or closed. */
  const [editing, setEditing] = useState<Snippet | "new" | null>(null);
  const [confirming, setConfirming] = useState<number | null>(null);

  useEffect(() => {
    snippets
      .list()
      .then(setList)
      .catch((e) => setError(String(e)));
  }, []);

  async function remove(id: number) {
    try {
      setList(await snippets.remove(id));
      setConfirming(null);
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  }

  return (
    <section className="page snippets">
      <header className="page-head">
        <h1>Snippets</h1>
        <p className="lead">Say a short phrase, get saved text.</p>
      </header>

      <button className="btn-honey snippets-add" data-testid="snippets-add" onClick={() => setEditing("new")}>
        Add new
      </button>
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}

      {list === null ? null : list.length === 0 ? (
        <div className="empty">
          <p className="empty-title">No snippets yet.</p>
          <p>
            Save text you type again and again under a short phrase. Say “my email signature” while dictating and
            Utter pastes your whole signature in its place, formatting and links included.
          </p>
        </div>
      ) : (
        <>
          <p className="count">
            {list.length} {list.length === 1 ? "snippet" : "snippets"}
          </p>
          <ul className="snippet-list">
            {list.map((s) => (
              <li key={s.id} className="snippet-row" data-testid="snippet-row">
                <span className="snippet-trigger">{s.trigger}</span>
                <span className="snippet-preview">{s.preview}</span>
                <span className="snippet-actions">
                  <button className="icon-btn" onClick={() => setEditing(s)} aria-label={`Edit ${s.trigger}`}>
                    <svg viewBox="0 0 24 24" aria-hidden="true">
                      <path d="M4 20h4L19 9a2.8 2.8 0 0 0-4-4L4 16zM13.5 6.5l4 4" />
                    </svg>
                  </button>
                  <button
                    className="icon-btn icon-btn-danger"
                    onClick={() => setConfirming(s.id)}
                    aria-label={`Delete ${s.trigger}`}
                  >
                    <svg viewBox="0 0 24 24" aria-hidden="true">
                      <path d="M4 7h16M9 7V4.5h6V7M6.5 7l1 13h9l1-13M10 11v5.5M14 11v5.5" />
                    </svg>
                  </button>
                </span>
                {confirming === s.id && (
                  <div className="confirm">
                    <span>Delete “{s.trigger}”?</span>
                    <button className="btn-danger" onClick={() => remove(s.id)}>
                      Yes, delete it
                    </button>
                    <button className="btn-quiet" onClick={() => setConfirming(null)}>
                      Cancel
                    </button>
                  </div>
                )}
              </li>
            ))}
          </ul>
        </>
      )}

      {editing && (
        <SnippetDialog
          snippet={editing === "new" ? null : editing}
          onClose={() => setEditing(null)}
          onSaved={setList}
        />
      )}
    </section>
  );
}
