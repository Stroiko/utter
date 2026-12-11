import { useEffect, useState } from "react";
import { Appearance } from "../components/Appearance";
import { Shortcuts } from "../components/Shortcuts";
import { Formatting } from "../components/Formatting";
import { Updates } from "../components/Updates";
import { autostart as autostartApi, mics as micApi, settings as api, type Mics, type Settings as SettingsData } from "../lib/api";

export function Settings() {
  const [settings, setSettings] = useState<SettingsData | null>(null);
  const [confirmOff, setConfirmOff] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [mics, setMics] = useState<Mics | null>(null);
  const [startWithWindows, setStartWithWindowsState] = useState<boolean | null>(null);

  useEffect(() => {
    api.get().then(setSettings).catch((e) => setError(String(e)));
    autostartApi
      .get()
      .then(setStartWithWindowsState)
      .catch((e) => setError(String(e)));
    // If listing fails, still offer "Windows default" so the user can always go back to it.
    micApi
      .list()
      .then(setMics)
      .catch((e) => {
        setMics({ devices: [], default: null });
        setError(String(e));
      });
  }, []);

  async function save(change: Promise<SettingsData>) {
    try {
      setSettings(await change);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  // A saved choice that's unplugged still shows, so the user sees why the default is in use.
  const chosen = settings?.mic_device ?? "";
  const missing = chosen !== "" && mics !== null && !mics.devices.some((d) => d.id === chosen);

  function pickMic(id: string) {
    const mic = mics?.devices.find((d) => d.id === id) ?? null;
    save(api.setMic(mic));
  }

  async function setSaveAudio(on: boolean) {
    try {
      setSettings(await api.setSaveAudio(on));
      setConfirmOff(false);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  async function setStartWithWindows(on: boolean) {
    try {
      setStartWithWindowsState(await autostartApi.set(on));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  async function setRemoveFillers(on: boolean) {
    try {
      setSettings(await api.setRemoveFillers(on));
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

      <Shortcuts />

      <Appearance />

      <Formatting />
      <div className="setting">
        <div>
          <label htmlFor="remove-fillers" className="setting-name">
            Remove filler words
          </label>
          <p className="setting-help">Takes out "um", "uh" and "hmm". Works without smart formatting.</p>
        </div>
        <button
          id="remove-fillers"
          role="switch"
          aria-checked={settings?.remove_fillers ?? false}
          className="switch"
          disabled={!settings}
          onClick={() => settings && setRemoveFillers(!settings.remove_fillers)}
        >
          <span className="switch-knob" />
        </button>
      </div>

      <h2 className="settings-section">Microphone</h2>
      <div className="setting">
        <div>
          <label htmlFor="mic" className="setting-name">
            Microphone
          </label>
          <p className="setting-help">
            {missing
              ? "That microphone isn't connected, so Utter is using the Windows default."
              : "Pick the mic Utter listens to. Webcam mics can miss the first second of each dictation."}
          </p>
        </div>
        <select
          id="mic"
          className="setting-select"
          disabled={!settings || !mics}
          value={chosen}
          onChange={(e) => pickMic(e.target.value)}
        >
          <option value="">Windows default{mics?.default ? ` (${mics.default.name})` : ""}</option>
          {mics?.devices.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name}
            </option>
          ))}
          {missing && <option value={chosen}>{settings?.mic_device_name ?? "Your microphone"} (not connected)</option>}
        </select>
      </div>
      <div className="setting">
        <div>
          <label htmlFor="show-indicator" className="setting-name">
            Show when Utter is listening
          </label>
          <p className="setting-help">A small bar at the bottom of the screen moves with your voice while you dictate.</p>
        </div>
        <button
          id="show-indicator"
          role="switch"
          aria-checked={settings?.show_indicator ?? false}
          className="switch"
          disabled={!settings}
          onClick={() => settings && save(api.setShowIndicator(!settings.show_indicator))}
        >
          <span className="switch-knob" />
        </button>
      </div>

      <h2 className="settings-section">Startup and tray</h2>
      <div className="setting">
        <div>
          <label htmlFor="start-with-windows" className="setting-name">
            Start with Windows
          </label>
          <p className="setting-help">
            Utter starts in the system tray when you sign in, so dictation is ready without opening it yourself.
          </p>
        </div>
        <button
          id="start-with-windows"
          role="switch"
          aria-checked={startWithWindows ?? false}
          className="switch"
          disabled={startWithWindows === null}
          onClick={() => startWithWindows !== null && setStartWithWindows(!startWithWindows)}
        >
          <span className="switch-knob" />
        </button>
      </div>
      <div className="setting">
        <div>
          <label htmlFor="close-to-tray" className="setting-name">
            Keep Utter running when I close the window
          </label>
          <p className="setting-help">
            {settings?.close_to_tray === false
              ? "Closing the window quits Utter, and dictation stops until you open it again."
              : "Closing the window hides Utter in the system tray, so dictation keeps working. To quit, right-click its tray icon."}
          </p>
        </div>
        <button
          id="close-to-tray"
          role="switch"
          aria-checked={settings?.close_to_tray ?? false}
          className="switch"
          disabled={!settings}
          onClick={() => settings && save(api.setCloseToTray(!settings.close_to_tray))}
        >
          <span className="switch-knob" />
        </button>
      </div>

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

      <Updates />
    </section>
  );
}
