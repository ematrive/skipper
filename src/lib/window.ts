/**
 * Which window of Skipper this page is in (src-tauri/src/windows.rs). The main one (`main`) keeps
 * what is single: the background checks (team, updates, tutorial); web pages and Testi move to the
 * window that shows them. Each window saves its
 * own session, under its id; the others (`main-2`, `main-3`…, ⌘⇧N) start from the Home when new,
 * and come back as they were when reopened at startup («Come alla chiusura»).
 * Read from Tauri's metadata (as `getCurrentWindow()` does), so no import: outside Tauri it is `main`.
 */
import { invoke } from "@tauri-apps/api/core";

export const WINDOW_LABEL: string = (() => {
  try {
    const w = (globalThis as { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } }).__TAURI_INTERNALS__;
    return w?.metadata?.currentWindow?.label ?? "main";
  } catch {
    return "main";
  }
})();

export const isMainWindow = () => WINDOW_LABEL === "main";

/** Set by the backend in the other windows: their id (key of their session) and whether reopened. */
const meta = (() => {
  try {
    return (globalThis as { __SKIPPER_WINDOW__?: { id?: string; restored?: boolean } }).__SKIPPER_WINDOW__ ?? null;
  } catch {
    return null;
  }
})();
/** `main` for the main window; for the others the id given when first opened (kept when reopened). */
export const WINDOW_ID: string = isMainWindow() ? "main" : (meta?.id ?? WINDOW_LABEL);
/** Reopened at startup with its session (a new window starts from the Home). */
export const WINDOW_RESTORED = !isMainWindow() && !!meta?.restored;
/** Suffix of what this window makes that must not mix with the others' (tmux sessions): empty in the main one. */
export const windowSuffix = () => (isMainWindow() ? "" : WINDOW_ID.slice(0, 6));

export const windowApi = {
  /** The other windows open at the last exit come back (main window, «Come alla chiusura»). */
  restore: (reopen: boolean) => invoke<number>("window_restore", { reopen }),
  /** Ids of the other windows open or to reopen (their saved sessions are kept). */
  ids: () => invoke<string[]>("window_ids"),
  /** A new window of the whole app (also ⌘⇧N in the menu). */
  newWindow: () => invoke<void>("window_new"),
};
