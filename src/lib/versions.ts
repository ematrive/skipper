/**
 * Versions of Note and Testi, and their trash (src-tauri/src/versions.rs): the previous text kept
 * before a save replaces it (at most one every 10 minutes, always when the text is emptied or
 * halved, another window or the Assistente overwrote it, before a restore), and what was deleted.
 */
import { invoke } from "@tauri-apps/api/core";
import type { NoteItem } from "./noteText";

export type VersionKind = "note" | "text";
export type VersionReason = "auto" | "big-change" | "conflict" | "assistant" | "restore" | "deleted";

export interface Version {
  id: number;
  kind: VersionKind;
  itemId: string;
  /** Unix milliseconds. */
  ts: number;
  reason: VersionReason;
  title: string;
  size: number;
  /** A note: the whole note then. A text: its path, name and type. */
  meta: Record<string, unknown> | null;
}

export const versionsApi = {
  list: (kind: VersionKind, id: string) => invoke<Version[]>("versions_list", { kind, id }),
  read: (id: number) => invoke<Version & { body: string }>("versions_read", { id }),
  trash: (kind: VersionKind) => invoke<Version[]>("versions_trash", { kind }),
  /** A text keeps what it has before the interface replaces it. */
  keep: (kind: VersionKind, id: string, title: string, body: string, meta?: Record<string, unknown>) => invoke<boolean>("versions_keep", { kind, id, title, body, meta }),
  restoreNote: (version: number) => invoke<NoteItem>("notes_restore_version", { version }),
  /** Deleted for good: one version, every version of an item, or the whole trash of a kind. */
  remove: (kind: VersionKind, what: { id?: number; item?: string; trash?: boolean }) => invoke<void>("versions_delete", { kind, ...what }),
};

export const REASON_LABEL: Record<VersionReason, string> = {
  auto: "salvataggio",
  "big-change": "prima che il testo si accorciasse",
  conflict: "sovrascritta da un'altra finestra",
  assistant: "prima dell'Assistente",
  restore: "prima di un ripristino",
  deleted: "eliminata",
};
