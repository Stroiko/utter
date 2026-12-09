import { useEffect, useRef, useState } from "react";
import { onShortcutKeys, shortcuts as api, type ShortcutId, type ShortcutInfo } from "../lib/api";

const HELP: Record<ShortcutId, string> = {
  push_to_talk: "Hold to dictate, let go to paste.",
  hands_free: "Press to start, press again to stop. Esc cancels.",
  paste_last: "Paste your last dictation again.",
};

function Keys({ keys }: { keys: string[] }) {
  return (
    <span className="keys">
      {keys.map((k, i) => (
        <span key={i} className="keys-item">
          {i > 0 && <span className="keys-plus">+</span>}
          <kbd>{k}</kbd>
        </span>
      ))}
    </span>
  );
}

/** Settings > Shortcuts: a summary row, and a dialog to change each shortcut. */
export function Shortcuts() {
  const [list, setList] = useState<ShortcutInfo[] | null>(null);
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.get().then(setList).catch((e) => setError(String(e)));
  }, []);

  const ptt = list?.find((s) => s.id === "push_to_talk");

  return (
    <>
      <h2 className="settings-section">Shortcuts</h2>
      <div className="setting">
        <div>
          <span className="setting-name">Keyboard shortcuts</span>
          <p className="setting-help shortcut-summary">
            {ptt ? (
              <>
                Hold <Keys keys={ptt.keys} /> and speak.
              </>
            ) : (
              (error ?? " ")
            )}
          </p>
        </div>
        <button type="button" className="setting-button" disabled={!list} onClick={() => setOpen(true)}>
          Change
        </button>
      </div>
      {open && list && <ShortcutsDialog list={list} onChange={setList} onClose={() => setOpen(false)} />}
    </>
  );
}

function ShortcutsDialog({
  list,
  onChange,
  onClose,
}: {
  list: ShortcutInfo[];
  onChange: (l: ShortcutInfo[]) => void;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [recording, setRecording] = useState<ShortcutId | null>(null);
  const [held, setHeld] = useState<string[]>([]);
  const [problem, setProblem] = useState<{ id: ShortcutId; message: string; keys: string[] } | null>(null);

  useEffect(() => {
    dialog.current?.showModal();
    const off = onShortcutKeys(setHeld);
    // While recording, every key is hidden from Windows: stop if the user goes to another window.
    const stop = () => api.cancelCapture().catch(() => {});
    window.addEventListener("blur", stop);
    return () => {
      stop();
      window.removeEventListener("blur", stop);
      off.then((f) => f());
    };
  }, []);

  async function record(id: ShortcutId) {
    if (recording) return;
    setRecording(id);
    setHeld([]);
    setProblem(null);
    try {
      const r = await api.capture(id);
      onChange(r.shortcuts);
      if (r.status === "refused") setProblem({ id, message: r.message ?? "That shortcut can't be used.", keys: r.keys });
    } catch (e) {
      setProblem({ id, message: String(e), keys: [] });
    } finally {
      setRecording(null);
      setHeld([]);
    }
  }

  async function reset(id: ShortcutId) {
    try {
      onChange(await api.reset(id));
      setProblem(null);
    } catch (e) {
      setProblem({ id, message: String(e), keys: [] });
    }
  }

  function close() {
    if (recording) api.cancelCapture().catch(() => {});
    dialog.current?.close();
  }

  return (
    <dialog
      ref={dialog}
      className="dialog shortcuts-dialog"
      aria-labelledby="shortcuts-title"
      onClose={onClose}
      onCancel={(e) => {
        // Esc while recording cancels the recording (handled by Utter), not the dialog.
        if (recording) e.preventDefault();
      }}
    >
      <h2 id="shortcuts-title">Shortcuts</h2>
      <p className="dialog-note shortcuts-intro">Click a shortcut, then press the keys you want and let go.</p>
      <ul className="shortcut-list">
        {list.map((s) => {
          const isRecording = recording === s.id;
          return (
            <li key={s.id} className="shortcut-row">
              <div className="shortcut-text">
                <span className="setting-name">{s.name}</span>
                <span className="setting-help">{HELP[s.id]}</span>
                {problem?.id === s.id && (
                  <span className="form-error shortcut-problem" role="alert">
                    {problem.keys.length > 0 && (
                      <>
                        <Keys keys={problem.keys} />{" "}
                      </>
                    )}
                    {problem.message}
                  </span>
                )}
              </div>
              <div className="shortcut-controls">
                <button
                  type="button"
                  className={`shortcut-keys${isRecording ? " is-recording" : ""}`}
                  aria-label={isRecording ? `Recording a new ${s.name} shortcut` : `Change ${s.name}, now ${s.keys.join(" + ")}`}
                  disabled={recording !== null && !isRecording}
                  onClick={() => record(s.id)}
                >
                  {isRecording ? held.length > 0 ? <Keys keys={held} /> : <span className="shortcut-listening">Press keys…</span> : <Keys keys={s.keys} />}
                </button>
                {isRecording ? (
                  <span className="shortcut-hint">Esc to cancel</span>
                ) : (
                  !s.is_default && (
                    <button type="button" className="shortcut-reset" disabled={recording !== null} onClick={() => reset(s.id)}>
                      Reset
                    </button>
                  )
                )}
              </div>
            </li>
          );
        })}
      </ul>
      <div className="dialog-actions">
        <button type="button" className="btn-honey" onClick={close}>
          Done
        </button>
      </div>
    </dialog>
  );
}
