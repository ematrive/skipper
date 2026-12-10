import { getCurrentWindow } from "@tauri-apps/api/window";
import { useSyncExternalStore } from "react";

/** User choice; "system" follows macOS (and changes with it). */
export type Theme = "light" | "dark" | "system";

const KEY = "connector:theme";
const media = window.matchMedia("(prefers-color-scheme: dark)");

function read(): Theme {
  try {
    const v = localStorage.getItem(KEY);
    return v === "light" || v === "dark" ? v : "system";
  } catch {
    return "system";
  }
}

let theme: Theme = read();
const listeners = new Set<() => void>();

const resolve = (t: Theme): "light" | "dark" => (t === "system" ? (media.matches ? "dark" : "light") : t);

/** `.dark` on <html> drives Tailwind's dark: variant (see index.css). */
function apply() {
  const dark = resolve(theme) === "dark";
  document.documentElement.classList.toggle("dark", dark);
  document.documentElement.style.colorScheme = dark ? "dark" : "light";
  // Native title bar / window chrome. Outside Tauri (browser previews) there is no window.
  try {
    void getCurrentWindow()
      .setTheme(theme === "system" ? null : theme)
      .catch(() => {});
  } catch {
    /* no window */
  }
  // The web pages (native webviews) don't follow the window: they get the resolved theme, so
  // «Sistema» changes them too when macOS changes.
  import("@tauri-apps/api/core")
    .then(({ invoke }) => invoke("web_set_theme", { dark }))
    .catch(() => {});
  listeners.forEach((l) => l());
}

media.addEventListener("change", () => theme === "system" && apply());
// Chosen in another window (⌘⇧N): the `storage` event, and again when this one comes to the front.
const syncTheme = () => {
  const t = read();
  if (t !== theme) {
    theme = t;
    apply();
  }
};
window.addEventListener("storage", (e) => e.key === KEY && syncTheme());
window.addEventListener("focus", syncTheme);
apply();

export function setTheme(t: Theme) {
  theme = t;
  try {
    if (t === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, t);
  } catch {
    /* not persisted */
  }
  apply();
}

let snapshot = { theme, resolved: resolve(theme) };
export function useTheme(): { theme: Theme; resolved: "light" | "dark" } {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => {
      const resolved = resolve(theme);
      if (snapshot.theme !== theme || snapshot.resolved !== resolved) snapshot = { theme, resolved };
      return snapshot;
    },
  );
}
