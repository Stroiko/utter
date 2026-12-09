import { useEffect, useRef, useState } from "react";
import { themes, type PresetInfo, type Theme, type ThemeState } from "../lib/api";

/** Custom colours start from the current theme so the first change is a small step. */
function customFrom(state: ThemeState): Extract<Theme, { kind: "custom" }> {
  if (state.theme.kind === "custom") return state.theme;
  const preset = state.presets.find((p) => state.theme.kind === "preset" && p.id === state.theme.id) ?? state.presets[0];
  return { kind: "custom", primary: preset.swatches[0], secondary: preset.swatches[1], tertiary: null };
}

function Swatches({ colors }: { colors: (string | null)[] }) {
  return (
    <span className="theme-swatches" aria-hidden="true">
      {colors.map((c, i) => (
        <i key={i} style={{ background: c ?? "transparent" }} className={c ? undefined : "theme-swatch-auto"} />
      ))}
    </span>
  );
}

/** Settings > Appearance: ready-made themes, or your own accent, background and sidebar colours. */
export function Appearance() {
  const [state, setState] = useState<ThemeState | null>(null);
  const [custom, setCustom] = useState<Extract<Theme, { kind: "custom" }> | null>(null);
  const [error, setError] = useState<string | null>(null);
  const pending = useRef<number | undefined>(undefined);

  useEffect(() => {
    themes
      .get()
      .then((s) => {
        setState(s);
        setCustom(customFrom(s));
      })
      .catch((e) => setError(String(e)));
    return () => window.clearTimeout(pending.current);
  }, []);

  async function choose(theme: Theme) {
    window.clearTimeout(pending.current);
    try {
      const next = await themes.set(theme);
      setState(next);
      // Custom starts from whichever ready-made theme was picked last.
      if (next.theme.kind === "preset") setCustom(customFrom(next));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  // Colour pickers fire continuously while dragging; save once things settle.
  function editCustom(change: Partial<Extract<Theme, { kind: "custom" }>>) {
    if (!custom) return;
    const next = { ...custom, ...change };
    setCustom(next);
    window.clearTimeout(pending.current);
    pending.current = window.setTimeout(() => void choose(next), 120);
  }

  if (!state || !custom) return error ? <p className="form-error">{error}</p> : null;

  const current = state.theme;
  // The sidebar colour Auto worked out, to show while Auto is on and to start from when it's off.
  const derivedSidebar = state.tokens.find(([n]) => n === "--sidebar")?.[1] ?? custom.secondary;
  const isPreset = (p: PresetInfo) => current.kind === "preset" && current.id === p.id;

  return (
    <>
      <h2 className="settings-section">Appearance</h2>
      <div className="theme-grid" role="radiogroup" aria-label="Theme">
        {state.presets.map((p) => (
          <button
            key={p.id}
            type="button"
            role="radio"
            aria-checked={isPreset(p)}
            className="theme-card"
            onClick={() => choose({ kind: "preset", id: p.id })}
          >
            <Swatches colors={[p.swatches[1], p.swatches[2], p.swatches[0]]} />
            {p.name}
          </button>
        ))}
        <button
          type="button"
          role="radio"
          aria-checked={current.kind === "custom"}
          className="theme-card"
          onClick={() => choose(custom)}
        >
          <Swatches colors={[custom.secondary, custom.tertiary, custom.primary]} />
          Custom
        </button>
      </div>

      {current.kind === "custom" && (
        <div className="theme-custom">
          <label className="theme-color">
            <input type="color" value={custom.primary} onChange={(e) => editCustom({ primary: e.target.value })} />
            <span>
              Accent <small>primary</small>
            </span>
          </label>
          <label className="theme-color">
            <input type="color" value={custom.secondary} onChange={(e) => editCustom({ secondary: e.target.value })} />
            <span>
              Background <small>secondary</small>
            </span>
          </label>
          <div className="theme-color">
            <input
              type="color"
              aria-label="Sidebar colour"
              value={custom.tertiary ?? derivedSidebar}
              disabled={custom.tertiary === null}
              onChange={(e) => editCustom({ tertiary: e.target.value })}
            />
            <span>
              Sidebar <small>tertiary</small>
              <label className="theme-auto">
                <input
                  type="checkbox"
                  checked={custom.tertiary === null}
                  onChange={(e) => editCustom({ tertiary: e.target.checked ? null : derivedSidebar })}
                />
                Auto
              </label>
            </span>
          </div>
          <p className="setting-help">Text colours adjust themselves so everything stays readable.</p>
        </div>
      )}
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
    </>
  );
}
