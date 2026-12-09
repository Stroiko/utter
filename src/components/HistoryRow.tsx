import { useState, type FormEvent } from "react";
import { history, type HistoryEntry } from "../lib/api";

const APP_NAMES: Record<string, string> = {
  "code.exe": "VS Code",
  "windowsterminal.exe": "Terminal",
  "msedge.exe": "Edge",
  "chrome.exe": "Chrome",
  "winword.exe": "Word",
  "outlook.exe": "Outlook",
};

export function appLabel(app: string | null): string | null {
  if (!app) return null;
  const key = app.toLowerCase();
  if (APP_NAMES[key]) return APP_NAMES[key];
  const base = key.replace(/\.exe$/, "");
  return base.charAt(0).toUpperCase() + base.slice(1);
}

type Retry = { state: "running" } | { state: "done"; text: string } | { state: "error"; message: string };

interface Props {
  entry: HistoryEntry;
  onChange: (entry: HistoryEntry) => void;
  onDeleted: (id: number) => void;
  /** Opens the "Use for testing" dialog (Task 7). */
  onMarkForTesting?: (entry: HistoryEntry) => void;
}

export function HistoryRow({ entry, onChange, onDeleted, onMarkForTesting }: Props) {
  const text = entry.corrected ?? entry.text;
  const words = text.split(/\s+/).filter(Boolean);
  const [fixing, setFixing] = useState<number | null>(null);
  const [draft, setDraft] = useState("");
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [retry, setRetry] = useState<Retry | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const time = new Date(entry.created_at * 1000).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const app = appLabel(entry.app);

  async function runRetry() {
    setRetry({ state: "running" });
    try {
      setRetry({ state: "done", text: await history.retry(entry.id) });
    } catch (e) {
      setRetry({ state: "error", message: String(e) });
    }
  }

  async function saveFix(e: FormEvent) {
    e.preventDefault();
    if (fixing === null || !draft.trim()) return;
    try {
      const updated = await history.fixWord(entry.id, fixing, draft);
      // Same edges the backend strips (history/edit.rs), so "C++" and ".NET" show as saved.
      const word = draft.trim().replace(/^["'([{“‘]+/u, "").replace(/[.,;:!?"')\]}”’]+$/u, "").trim();
      onChange(updated);
      setFixing(null);
      setDraft("");
      setError(null);
      setNotice(`Added “${word}” to your dictionary.`);
      if (updated.has_audio) runRetry();
    } catch (err) {
      setError(String(err));
    }
  }

  async function keepRetry(newText: string) {
    try {
      onChange(await history.setCorrected(entry.id, newText));
      setRetry(null);
    } catch (err) {
      setError(String(err));
    }
  }

  async function remove() {
    try {
      await history.remove(entry.id);
      onDeleted(entry.id);
    } catch (err) {
      setError(String(err));
    }
  }

  async function unmark() {
    try {
      onChange(await history.setTesting(entry.id, false));
    } catch (err) {
      setError(String(err));
    }
  }

  return (
    <li className="entry">
      <time className="entry-time" dateTime={new Date(entry.created_at * 1000).toISOString()}>
        {time}
      </time>
      <div className="entry-body">
        {entry.snippet ? (
          <p className="entry-text entry-text-snippet">{entry.text}</p>
        ) : (
          <p className="entry-text">
            {words.map((w, i) => (
              <span key={i}>
                <button
                  className={`w${fixing === i ? " w-active" : ""}`}
                  onClick={() => {
                    setFixing(i);
                    setDraft("");
                    setNotice(null);
                  }}
                  title="Fix this word"
                >
                  {w}
                </button>{" "}
              </span>
            ))}
          </p>
        )}
        <div className="entry-meta">
          {app && <span>{app}</span>}
          {entry.snippet && (
            <span className="tag" data-testid="history-snippet-tag">
              snippet
            </span>
          )}
          {!entry.pasted && <span className="tag">left on clipboard</span>}
          {entry.corrected && <span className="tag">edited</span>}
          {entry.for_testing && <span className="tag tag-honey">test clip</span>}
        </div>

        {fixing !== null && (
          <form className="fix" onSubmit={saveFix}>
            <label htmlFor={`fix-${entry.id}`}>
              “{words[fixing]}” should be:
            </label>
            <input
              id={`fix-${entry.id}`}
              autoFocus
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              maxLength={60}
              autoComplete="off"
              spellCheck={false}
              onKeyDown={(e) => e.key === "Escape" && setFixing(null)}
            />
            <button type="submit" className="btn-honey" disabled={!draft.trim()}>
              Save
            </button>
            <button type="button" className="btn-quiet" onClick={() => setFixing(null)}>
              Cancel
            </button>
          </form>
        )}

        {notice && <p className="entry-notice">{notice}</p>}

        {retry?.state === "running" && <p className="entry-notice">Re-listening…</p>}
        {retry?.state === "done" && (
          <div className="retry">
            {retry.text === text ? (
              <p>Same result with your current dictionary.</p>
            ) : (
              <p>
                <span className="retry-label">Now hears:</span> {retry.text}
              </p>
            )}
            <div className="retry-actions">
              {retry.text !== text && retry.text && (
                <button className="btn-honey" onClick={() => keepRetry(retry.text)}>
                  Keep
                </button>
              )}
              <button className="btn-quiet" onClick={() => setRetry(null)}>
                Dismiss
              </button>
            </div>
          </div>
        )}
        {retry?.state === "error" && <p className="form-error">{retry.message}</p>}
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}

        {confirmDelete && (
          <div className="confirm">
            <span>Delete this dictation?</span>
            <button className="btn-danger" onClick={remove}>
              Delete
            </button>
            <button className="btn-quiet" onClick={() => setConfirmDelete(false)}>
              Keep
            </button>
          </div>
        )}
      </div>

      <div className="entry-actions">
        <button onClick={() => navigator.clipboard.writeText(text).then(() => setNotice("Copied."))}>Copy</button>
        {entry.has_audio && !entry.snippet && (
          <button onClick={runRetry} disabled={retry?.state === "running"}>
            Retry
          </button>
        )}
        {entry.has_audio && !entry.snippet && onMarkForTesting && !entry.for_testing && (
          <button onClick={() => onMarkForTesting(entry)}>Use for testing</button>
        )}
        {entry.for_testing && <button onClick={unmark}>Unmark</button>}
        <button onClick={() => setConfirmDelete(true)}>Delete</button>
      </div>
    </li>
  );
}
