import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { updates, type UpdateInfo } from "../lib/api";

type State =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "checked"; info: UpdateInfo }
  | { kind: "installing"; info: UpdateInfo };

/** Settings > Updates: asks GitHub for the latest release only when the user clicks. */
export function Updates() {
  const [version, setVersion] = useState("");
  const [state, setState] = useState<State>({ kind: "idle" });
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
  }, []);

  async function check() {
    setState({ kind: "checking" });
    setError(null);
    try {
      setState({ kind: "checked", info: await updates.check() });
    } catch (e) {
      setState({ kind: "idle" });
      setError(String(e));
    }
  }

  async function install(info: UpdateInfo) {
    setState({ kind: "installing", info });
    setError(null);
    try {
      await updates.install(info.latest!); // Utter quits once the installer starts.
    } catch (e) {
      setState({ kind: "idle" }); // the offer may be stale: let the user check again
      setError(String(e));
    }
  }

  const info = state.kind === "checked" || state.kind === "installing" ? state.info : null;

  return (
    <>
      <h2 className="settings-section">Updates</h2>
      <div className="setting">
        <div>
          <span className="setting-name">Utter {version}</span>
          <p className="setting-help" aria-live="polite">
            {state.kind === "idle" && "Utter never checks on its own. Click to look for a newer version on GitHub."}
            {state.kind === "checking" && "Checking…"}
            {info && info.latest === null && "No release is published yet."}
            {info && info.latest !== null && !info.newer && "You have the latest version."}
            {info?.newer && state.kind === "checked" && info.installable && `Utter ${info.latest} is available.`}
            {info?.newer && !info.installable && `Utter ${info.latest} is available. Download it from the release page.`}
            {state.kind === "installing" && "Downloading the update… Utter closes, installs it and opens again."}
          </p>
        </div>
        <div className="update-actions">
          {info?.newer && info.notes_url && (
            <button type="button" className="btn-quiet" onClick={() => updates.openNotes(info.notes_url!).catch((e) => setError(String(e)))}>
              {info.installable ? "What's new" : "Open release page"}
            </button>
          )}
          {info?.newer && info.installable ? (
            <button type="button" className="btn-honey" disabled={state.kind === "installing"} onClick={() => install(info)}>
              Update to {info.latest}
            </button>
          ) : info?.newer ? null : (
            <button type="button" className="btn-quiet" disabled={state.kind === "checking"} onClick={check}>
              Check for updates
            </button>
          )}
        </div>
      </div>
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
    </>
  );
}
