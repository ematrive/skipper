import { useSyncExternalStore } from "react";
import { toAppError } from "./api";
import { diagLog } from "./diaglog";

/**
 * App-wide messages ("Salvato …", "Copiato", errors of an action): one place on screen, the bottom-right
 * stack shared with the jobs (JobsPanel). ok/info close by themselves after 5 s, warn after 10 s (hover
 * keeps them), err stays until closed. The same text (or `key`) replaces the previous one instead of stacking.
 * Errors about the state of a view (it could not load) or of a form stay inline next to it.
 */
export type Tone = "ok" | "info" | "warn" | "err";

export interface Note {
  id: number;
  key: string;
  text: string;
  tone: Tone;
  sticky: boolean;
  /** A button next to the text («Annulla»): runs, then the message closes. */
  action?: { label: string; run: () => void };
  /** How long it stays (ms), instead of 5 s (10 s for warn). */
  ms?: number;
}

let notes: Note[] = [];
let seq = 0;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());

export function notify(text: string, tone: Tone = "ok", opts: { key?: string; sticky?: boolean; action?: Note["action"]; ms?: number } = {}) {
  if (!text) return;
  if (tone === "err") diagLog("warn", `messaggio di errore: ${text}`);
  const key = opts.key ?? text;
  const note: Note = { id: ++seq, key, text, tone, sticky: opts.sticky ?? tone === "err", action: opts.action, ms: opts.ms };
  notes = [note, ...notes.filter((n) => n.key !== key)].slice(0, 6);
  emit();
}

/** Error of an action, from an exception or a string. */
export const notifyError = (e: unknown, prefix?: string) => {
  const msg = e instanceof Error ? e.message : toAppError(e).message;
  notify(prefix ? `${prefix}: ${msg}` : msg, "err");
};

export function dismissNote(id: number) {
  notes = notes.filter((n) => n.id !== id);
  emit();
}

/** Removes the message with this key (e.g. a «working…» message once the work is over). */
export function dismissNoteKey(key: string) {
  if (!notes.some((n) => n.key === key)) return;
  notes = notes.filter((n) => n.key !== key);
  emit();
}

export function useNotes(): Note[] {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => notes,
  );
}
