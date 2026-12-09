import { getCurrentWindow } from "@tauri-apps/api/window";
import { autostart, onThemeChanged, themes, type ThemeTokens } from "./api";

/** Sets the theme's colours on this window. styles.css keeps Cream as the fallback. */
export function applyTokens(tokens: ThemeTokens) {
  const root = document.documentElement.style;
  for (const [name, value] of tokens) root.setProperty(name, value);
}

/**
 * Applies the saved theme now and follows later changes. Call once per window, before render.
 * The main window starts hidden (no flash of the wrong theme): `show` reveals it once coloured.
 */
export function followTheme({ show = false }: { show?: boolean } = {}) {
  themes
    .get()
    .then((s) => applyTokens(s.tokens))
    .catch(() => {})
    .finally(() => {
      if (show) requestAnimationFrame(() => void reveal());
    });
  onThemeChanged(applyTokens).catch(() => {});
}

/** Shows the main window. Started by Windows at sign-in, it opens minimized to the taskbar. */
async function reveal() {
  const win = getCurrentWindow();
  if (await autostart.launchedAtLogin().catch(() => false)) await win.minimize().catch(() => {});
  await win.show().catch(() => {});
}
