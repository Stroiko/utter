import { useEffect } from "react";
import { themes, trayNotice } from "../lib/api";
import { applyTokens } from "../lib/theme";

/** React's dev-only second run of the effect must not ask twice. */
let asked = false;

/**
 * The one-time notice by the tray, the first time closing the window hides Utter there. It looks
 * like the "Add this word?" prompt. The window is made for this one showing and starts hidden:
 * once the theme's colours are on, it asks to be shown.
 */
export function TrayNotice() {
  useEffect(() => {
    if (asked) return;
    asked = true;
    themes
      .get()
      .then((s) => applyTokens(s.tokens))
      .catch(() => {})
      .finally(() => trayNotice.ready().catch(() => {}));
  }, []);

  return (
    <div className="suggest tray-notice" role="dialog" aria-label="Utter is still running">
      <div className="suggest-text">
        <p className="suggest-title">Utter is still running</p>
        <p className="suggest-detail">
          It's in the system tray by the clock (look under the ^ arrow). Right-click its icon to quit.
        </p>
      </div>
      <div className="suggest-actions">
        <button type="button" className="suggest-add" onClick={() => trayNotice.close().catch(() => {})}>
          Got it
        </button>
      </div>
    </div>
  );
}
