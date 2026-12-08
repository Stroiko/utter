import { useEffect, useState } from "react";
import { settings as api, type Settings as SettingsData } from "../lib/api";

export function Settings() {
  const [settings, setSettings] = useState<SettingsData | null>(null);
  const [confirmOff, setConfirmOff] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.get().then(setSettings).catch((e) => setError(String(e)));
  }, []);

  async function setSaveAudio(on: boolean) {
    try {
      setSettings(await api.setSaveAudio(on));
      setConfirmOff(false);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  async function setLearnCorrections(on: boolean) {
    try {
      setSettings(await api.setLearnCorrections(on));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <section className="page settings">
      <header className="page-head">
        <h1>Settings</h1>
      </header>

      <h2 className="settings-section">Privacy</h2>
      <div className="setting">
        <div>
          <label htmlFor="save-audio" className="setting-name">
            Save audio of my dictations
          </label>
          <p className="setting-help">
            Lets you re-run a dictation after adding words to your dictionary. Audio stays on this PC and is
            deleted after 7 days.
          </p>
        </div>
        <button
          id="save-audio"
          role="switch"
          aria-checked={settings?.save_audio ?? false}
          className="switch"
          disabled={!settings}
          onClick={() => (settings?.save_audio ? setConfirmOff(true) : setSaveAudio(true))}
        >
          <span className="switch-knob" />
        </button>
      </div>
      {confirmOff && (
        <div className="confirm">
          <span>Turn off and delete saved audio? Clips marked for testing are kept.</span>
          <button className="btn-danger" onClick={() => setSaveAudio(false)}>
            Turn off and delete
          </button>
          <button className="btn-quiet" onClick={() => setConfirmOff(false)}>
            Cancel
          </button>
        </div>
      )}
      <div className="setting">
        <div>
          <label htmlFor="learn-corrections" className="setting-name">
            Learn from my corrections
          </label>
          <p className="setting-help">
            After Utter pastes, it watches only that text for 30 seconds. If you retype a word, it offers to add it
            to your dictionary. Nothing is saved unless you click Add.
          </p>
        </div>
        <button
          id="learn-corrections"
          role="switch"
          aria-checked={settings?.learn_corrections ?? false}
          className="switch"
          disabled={!settings}
          onClick={() => settings && setLearnCorrections(!settings.learn_corrections)}
        >
          <span className="switch-knob" />
        </button>
      </div>
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}

      <p className="coming">Hotkeys, microphone and start with Windows are coming in a later build.</p>
    </section>
  );
}
