/**
 * «Note»: the notes kept on this Mac (table `notes`, src-tauri/src/notes.rs), shared by the view,
 * ⌘K and the reminders. Reloaded when the backend says a note changed (another window, the
 * Assistente, a reminder).
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import type { NoteItem, NoteKind } from "./noteText";
import { WINDOW_LABEL } from "./window";
import { openPrompt } from "./prompts";

export const notesApi = {
  list: () => invoke<NoteItem[]>("notes_list"),
  save: (note: NoteItem) => invoke<NoteItem>("notes_save", { note }),
  remove: (id: string) => invoke<void>("notes_delete", { id }),
};

interface State {
  notes: NoteItem[];
  loaded: boolean;
  /** Bumped when a note changed outside the view (it reloads the open one, if not being edited). */
  external: { id: string; n: number };
}
let state: State = { notes: [], loaded: false, external: { id: "", n: 0 } };
const subs = new Set<() => void>();
const set = (s: Partial<State>) => {
  state = { ...state, ...s };
  subs.forEach((f) => f());
};

export async function reloadNotes() {
  try {
    set({ notes: await notesApi.list(), loaded: true });
  } catch {
    /* outside Tauri */
  }
}

/**
 * The `updatedAt` each note's next save from this window is based on (notes.rs checks it): moved
 * on by this window's own saves, not by reloads (a note changed elsewhere while being edited
 * must come out as a conflict, its text kept among the Versioni).
 */
export const noteBase = new Map<string, string>();
export function knownNote(n: NoteItem) {
  const b = noteBase.get(n.id);
  if (n.updatedAt && (!b || n.updatedAt > b)) noteBase.set(n.id, n.updatedAt);
}

/** A note saved by the view: in the list at once, without reloading them all. */
export function putNote(n: NoteItem) {
  knownNote(n);
  set({ notes: [n, ...state.notes.filter((x) => x.id !== n.id)] });
}

/** A note changed outside the view (a reminder's «Rimanda» or «Fatto»): the view takes it. */
export function noteChangedHere(n: NoteItem) {
  putNote(n);
  set({ external: { id: n.id, n: state.external.n + 1 } });
}

export function dropNote(id: string) {
  set({ notes: state.notes.filter((x) => x.id !== id) });
}

let started = false;
function start() {
  if (started) return;
  started = true;
  void reloadNotes();
  // From another window, the Assistente or a reminder (a window's own saves are already here).
  void listen<{ id: string; from: string } | string>("notes:changed", (e) => {
    const { id, from } = typeof e.payload === "string" ? { id: e.payload, from: "" } : e.payload;
    if (from && from === WINDOW_LABEL) return;
    void reloadNotes().then(() => set({ external: { id, n: state.external.n + 1 } }));
  }).catch(() => {});
}

export function useNotes(): State {
  start();
  return useSyncExternalStore(
    (f) => (subs.add(f), () => void subs.delete(f)),
    () => state,
  );
}

// ---------- Opening ----------

export const NOTES_EVENT = "connector:notes";
export type NotesRequest = { select?: string; create?: NoteKind };
let request: NotesRequest | null = null;

/** Shows «Note», on a note or on a new one of that kind. */
export function openNotes(r: NotesRequest = {}) {
  // A prompt is written only in its project (lib/prompts.ts).
  const p = r.select ? state.notes.find((n) => n.id === r.select && n.kind === "prompt") : undefined;
  if (p) return openPrompt(p);
  request = r;
  window.dispatchEvent(new CustomEvent(NOTES_EVENT, { detail: r }));
}

/** The view takes the pending request, if any. */
export function takeNotesRequest(): NotesRequest | null {
  const r = request;
  request = null;
  return r;
}
