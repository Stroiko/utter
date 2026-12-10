import { useEffect, useState } from "react";
import { onSpeechModel, speechModel, type SpeechModelState } from "../lib/api";

const mb = (bytes: number) => `${Math.round(bytes / 1_000_000)} MB`;

/** First run: shows the speech model download, and a Retry button if it fails. Hidden once ready. */
export function SpeechModelBanner() {
  const [state, setState] = useState<SpeechModelState | null>(null);

  // Events are the source of truth. The status snapshot is read only after the listener is in
  // place, and used only if no event has arrived since (an event is always newer).
  useEffect(() => {
    let heard = false;
    let live = true;
    const off = onSpeechModel((s) => {
      heard = true;
      setState(s);
    });
    off
      .then(() => speechModel.status())
      .then((s) => {
        if (live && !heard) setState(s);
      })
      .catch(() => {});
    return () => {
      live = false;
      off.then((f) => f());
    };
  }, []);

  // "missing" only lasts until the download starts (or the CPU check reports why it never will).
  if (!state || state.kind === "ready" || state.kind === "missing") return null;

  if (state.kind === "error") {
    return (
      <div className="speech-model" role="alert">
        <strong>Couldn't download the speech model.</strong>
        <span className="speech-model-detail">
          Utter needs it to dictate. Check your internet connection and try again. ({state.message})
        </span>
        <div className="speech-model-row">
          <button
            type="button"
            className="btn-honey"
            // The reply is a snapshot that can be older than the events the retry emits (a fast
            // failure), so the banner follows the events only.
            onClick={() => speechModel.retry().catch(() => {})}
          >
            Retry
          </button>
        </div>
      </div>
    );
  }

  const done = state.kind === "downloading" ? state.done : 0;
  const total = state.kind === "downloading" ? state.total : 0;
  return (
    <div className="speech-model" aria-live="polite">
      <strong>Getting Utter ready</strong>
      <span className="speech-model-detail">
        Downloading the speech model, once. Dictation starts as soon as it's done.
      </span>
      <div className="speech-model-row">
        <progress className="formatting-progress" value={done} max={Math.max(1, total)} />
        <span className="setting-help">{total > 0 ? `${mb(done)} of ${mb(total)}` : "Starting…"}</span>
      </div>
    </div>
  );
}
