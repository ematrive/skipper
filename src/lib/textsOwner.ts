/**
 * Testi in one window at a time (src-tauri/src/texts_owner.rs): like a web page they move to the
 * window that shows them. The window that has them saves everything when another one asks, then
 * unloads them; the one asking loads them after that.
 */
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { WINDOW_LABEL } from "./window";

/** `known`: the backend has answered (a new object each time, so «nobody» re-renders too). */
let snap: { owner: string | null; known: boolean } = { owner: null, known: false };
const subs = new Set<() => void>();
const set = (o: string | null) => {
  snap = { owner: o, known: true };
  subs.forEach((f) => f());
};

/** Saves every tab of the Testi loaded here (TextsView registers it while mounted). */
let flusher: (() => Promise<unknown>) | null = null;
export function setTextsFlusher(f: (() => Promise<unknown>) | null) {
  flusher = f;
}

let started = false;
function start() {
  if (started) return;
  started = true;
  void invoke<string | null>("texts_owner").then((o) => set(o ?? null), () => set(null));
  void listen<{ owner: string | null }>("texts:owner", (e) => set(e.payload.owner)).catch(() => {});
  // Another window wants them: everything saved, then «released».
  void listen<{ from: string }>("texts:release", (e) => {
    if (e.payload.from !== WINDOW_LABEL) return;
    void (flusher ? flusher() : Promise.resolve())
      .catch(() => {})
      .finally(() => void invoke("texts_released").catch(() => {}));
  }).catch(() => {});
}

/** Who has Testi: `null` nobody yet; `known` false until the backend answered. */
export function useTextsOwner(): { owner: string | null; known: boolean; mine: boolean } {
  start();
  const s = useSyncExternalStore(
    (f) => (subs.add(f), () => void subs.delete(f)),
    () => snap,
  );
  return { owner: s.owner, known: s.known, mine: s.owner === WINDOW_LABEL };
}

/** Testi to this window (the one that has them saves first). */
export const claimTexts = () => invoke<void>("texts_claim");
/** This window has Testi, or nobody does (Finder files go there). */
export function textsHere() {
  start();
  return snap.owner === WINDOW_LABEL || (snap.owner === null && WINDOW_LABEL === "main");
}
