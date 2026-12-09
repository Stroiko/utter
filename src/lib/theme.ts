import { onThemeChanged, themes, type ThemeTokens } from "./api";

/** Sets the theme's colours on this window. styles.css keeps Cream as the fallback. */
export function applyTokens(tokens: ThemeTokens) {
  const root = document.documentElement.style;
  for (const [name, value] of tokens) root.setProperty(name, value);
}

/** Applies the saved theme now and follows later changes. Call once per window, before render. */
export function followTheme() {
  themes
    .get()
    .then((s) => applyTokens(s.tokens))
    .catch(() => {});
  onThemeChanged(applyTokens).catch(() => {});
}
