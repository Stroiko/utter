import { useEffect, useState } from "react";
import { formatting, onFormattingStatus, type FormattingStatus } from "../lib/api";

const mb = (bytes: number) => `${Math.round(bytes / 1_000_000)} MB`;

/** Settings > Formatting: smart formatting (the optional cleanup model). */
export function Formatting() {
  const [status, setStatus] = useState<FormattingStatus | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    formatting.status().then(setStatus).catch((e) => setError(String(e)));
    const off = onFormattingStatus(setStatus);
    return () => {
      off.then((f) => f()).catch(() => {});
    };
  }, []);

  async function run(action: Promise<FormattingStatus | void>) {
    try {
      const next = await action;
      if (next) setStatus(next);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  if (!status) return error ? <p className="form-error">{error}</p> : null;
  const m = status.model;

  return (
    <>
      <h2 className="settings-section">Formatting</h2>
      <div className="setting">
        <div>
          <label htmlFor="smart-formatting" className="setting-name">
            Smart formatting
          </label>
          <p className="setting-help">
            Adds quotes, numbered lists and self-corrections, e.g. It contains "is" and "is not". Runs on this PC;
            uses about 600 MB of memory while on. Turning it on downloads its model once ({mb(status.size_bytes)}).
          </p>
        </div>
        <button
          id="smart-formatting"
          role="switch"
          aria-checked={status.enabled}
          className="switch"
          onClick={() => run(formatting.setEnabled(!status.enabled))}
        >
          <span className="switch-knob" />
        </button>
      </div>

      <div className="formatting-model" aria-live="polite">
        {m.kind === "missing" &&
          (status.published ? (
            <button type="button" className="btn-honey" onClick={() => run(formatting.download())}>
              Download ({mb(status.size_bytes)})
            </button>
          ) : (
            <span className="setting-help">The formatting model isn't published yet.</span>
          ))}
        {m.kind === "downloading" && (
          <>
            <progress className="formatting-progress" value={m.done} max={m.total} />
            <span className="setting-help">{Math.floor((100 * m.done) / Math.max(1, m.total))}%</span>
            <button type="button" className="btn-quiet" onClick={() => run(formatting.cancelDownload())}>
              Cancel
            </button>
          </>
        )}
        {m.kind === "starting" && <span className="setting-help">Starting…</span>}
        {(m.kind === "ready" || m.kind === "running") && (
          <>
            <span className="setting-help">{m.kind === "running" ? "Ready" : "Downloaded"}</span>
            <button
              type="button"
              className="btn-quiet"
              onClick={() =>
                window.confirm(`Remove the formatting model (${mb(status.size_bytes)})? You can download it again later.`) &&
                run(formatting.remove())
              }
            >
              Remove
            </button>
          </>
        )}
        {m.kind === "error" && (
          <>
            <span className="form-error">{m.message}</span>
            {/* The model is there (it failed to start or stopped): restart it. Otherwise download again. */}
            {m.model_present ? (
              <button type="button" className="btn-quiet" onClick={() => run(formatting.setEnabled(true))}>
                Retry
              </button>
            ) : (
              status.published && (
                <button type="button" className="btn-quiet" onClick={() => run(formatting.download())}>
                  Retry
                </button>
              )
            )}
          </>
        )}
      </div>
      <p className="setting-help formatting-credits">Uses Qwen3-0.6B (Apache-2.0) and llama.cpp (MIT).</p>
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
    </>
  );
}
