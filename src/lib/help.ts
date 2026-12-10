import { useSyncExternalStore } from "react";

/** Opens the in-app manual at a topic: "capitolo" or "capitolo#sezione" (see docs/manuale). */
export function openHelp(topic?: string) {
  window.dispatchEvent(new CustomEvent<string | undefined>("connector:help", { detail: topic }));
}

/** Opens the «what's new» tutorial of a version (docs/novita/<version>.md). */
export function showTour(version: string) {
  window.dispatchEvent(new CustomEvent<string>("connector:tour", { detail: version }));
}

/** Opens a step-by-step guide (docs/guide/<id>.md), e.g. "desktop-remoto". */
export function showGuide(id: string) {
  window.dispatchEvent(new CustomEvent<string>("connector:guide", { detail: id }));
}

const SEEN_KEY = "connector:lastSeenVersion";
const seenListeners = new Set<() => void>();
let lastSeen: string | null = (() => {
  try {
    return localStorage.getItem(SEEN_KEY);
  } catch {
    // Storage unavailable: behave as already seen (no banner, no tutorial).
    return __APP_VERSION__;
  }
})();

/** Version whose notes or tutorial the user has already seen (null on a fresh install). */
export const lastSeenVersion = () => lastSeen;

export function markVersionSeen() {
  lastSeen = __APP_VERSION__;
  try {
    localStorage.setItem(SEEN_KEY, __APP_VERSION__);
  } catch {
    /* not persisted */
  }
  seenListeners.forEach((l) => l());
}

/** True until the user has seen (or dismissed) the notes of the running version. */
export function useUnseenVersion(): boolean {
  return useSyncExternalStore(
    (l) => {
      seenListeners.add(l);
      return () => seenListeners.delete(l);
    },
    () => lastSeen !== __APP_VERSION__,
  );
}
