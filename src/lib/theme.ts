import type { ThemeMode } from "./ipc";

/**
 * Applies the selected theme override onto `<html data-theme="...">`.
 * When `auto`, the attribute is removed so `@media (prefers-color-scheme)` takes over.
 */
export function applyTheme(theme: ThemeMode) {
  const root = document.documentElement;
  if (theme === "dark" || theme === "light") {
    root.dataset.theme = theme;
  } else {
    delete root.dataset.theme;
  }
}
