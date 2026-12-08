import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

/**
 * Utter draws its own title bar (the Windows frame is hidden, so no accent-coloured border shows).
 * The empty strip moves the window; double-clicking it maximises.
 */
export function TitleBar() {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    const sync = () => win.isMaximized().then(setMaximized).catch(() => {});
    sync();
    // Also catches maximise by double-click, Win+Up or snapping, not just our button.
    const off = win.onResized(sync);
    return () => {
      off.then((f) => f()).catch(() => {});
    };
  }, []);

  const win = getCurrentWindow();

  return (
    <header className="titlebar">
      <div className="titlebar-drag" data-tauri-drag-region />
      <div className="titlebar-buttons">
        <button type="button" className="titlebar-button" aria-label="Minimise" onClick={() => win.minimize()}>
          <svg viewBox="0 0 10 10" aria-hidden="true">
            <path d="M0 5h10" />
          </svg>
        </button>
        <button
          type="button"
          className="titlebar-button"
          aria-label={maximized ? "Restore" : "Maximise"}
          onClick={() => win.toggleMaximize()}
        >
          <svg viewBox="0 0 10 10" aria-hidden="true">
            {maximized ? (
              <>
                <path d="M2.5 2.5V.5h7v7h-2" />
                <rect x=".5" y="2.5" width="7" height="7" />
              </>
            ) : (
              <rect x=".5" y=".5" width="9" height="9" />
            )}
          </svg>
        </button>
        <button type="button" className="titlebar-button titlebar-close" aria-label="Close" onClick={() => win.close()}>
          <svg viewBox="0 0 10 10" aria-hidden="true">
            <path d="M.5.5l9 9M9.5.5l-9 9" />
          </svg>
        </button>
      </div>
    </header>
  );
}
