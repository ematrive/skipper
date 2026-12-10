/**
 * «Password»: logins kept in Skipper, for the Pagine web and anything else. The backend keeps
 * them (passwords and notes in the vault) and asks Touch ID before showing, copying or filling
 * one; here: the calls, and the shared state of the pages (logins that fit the page in view, a
 * login sent by a page waiting for «Salva»). The interface never receives a captured password.
 */
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { notify } from "./notify";
import { errMsg } from "./api";

export interface Login {
  id: string;
  name: string;
  /** As written ("" for logins that are not a site). */
  url: string;
  /** `https://host[:port]` of `url`, "" when it is not a web address. */
  origin: string;
  username: string;
  hasNote: boolean;
  createdAt: number;
  updatedAt: number;
  lastUsedAt?: number | null;
}

export interface LoginInput {
  id?: string | null;
  name: string;
  url: string;
  username: string;
  /** null = keep, "" = delete. */
  password?: string | null;
  note?: string | null;
}

export interface PwSettings {
  offer: boolean;
  unlockMinutes: number;
  never: string[];
}

export interface PwState {
  unlocked: boolean;
  secondsLeft: number;
}

export interface Captured {
  id: string;
  origin: string;
  site: string;
  username: string;
  update: boolean;
}

export const pwApi = {
  list: () => invoke<Login[]>("pw_list"),
  save: (input: LoginInput) => invoke<Login>("pw_save", { input }),
  remove: (id: string) => invoke<void>("pw_delete", { id }),
  reveal: (id: string) => invoke<{ password: string; note: string }>("pw_reveal", { id }),
  copy: (id: string) => invoke<void>("pw_copy", { id }),
  importCsv: (path: string) => invoke<{ added: number; updated: number; skipped: number }>("pw_import_csv", { path }),
  state: () => invoke<PwState>("pw_state"),
  lock: () => invoke<PwState>("pw_lock"),
  unlock: () => invoke<PwState>("pw_unlock"),
  settings: () => invoke<PwSettings>("pw_settings_get"),
  setSettings: (value: PwSettings) => invoke<PwSettings>("pw_settings_set", { value }),
  savePending: (pageId: string) => invoke<Login>("pw_save_pending", { pageId }),
  dismissPending: (pageId: string, never: boolean) => invoke<void>("pw_dismiss_pending", { pageId, never }),
  forPage: (id: string) => invoke<Login[]>("web_logins", { id }),
  fill: (id: string, loginId: string) => invoke<void>("web_fill", { id, loginId }),
};

// ---------- Shared state ----------

interface State {
  logins: Login[];
  lock: PwState;
  /** Logins that fit the login form shown by each page. */
  available: Record<string, Login[]>;
  /** A login sent by each page, waiting for «Salva». */
  captured: Record<string, Captured>;
}
let state: State = { logins: [], lock: { unlocked: false, secondsLeft: 0 }, available: {}, captured: {} };
const subs = new Set<() => void>();
const set = (s: Partial<State>) => {
  state = { ...state, ...s };
  subs.forEach((f) => f());
};

export async function reloadLogins() {
  try {
    set({ logins: await pwApi.list() });
  } catch {
    /* outside Tauri */
  }
}

let relockTimer: ReturnType<typeof setTimeout> | undefined;
function setLock(lock: PwState) {
  set({ lock });
  clearTimeout(relockTimer);
  // Closed again by time: the backend sends nothing then.
  if (lock.unlocked) relockTimer = setTimeout(() => set({ lock: { unlocked: false, secondsLeft: 0 } }), lock.secondsLeft * 1000 + 500);
}

let started = false;
function start() {
  if (started) return;
  started = true;
  void reloadLogins();
  void pwApi.state().then(setLock, () => {});
  void listen<PwState>("pw:state", (e) => setLock(e.payload)).catch(() => {});
  void listen<{ id: string; logins: Login[] }>("web:login-available", (e) => set({ available: { ...state.available, [e.payload.id]: e.payload.logins } })).catch(() => {});
  void listen<Captured>("web:login-captured", (e) => set({ captured: { ...state.captured, [e.payload.id]: e.payload } })).catch(() => {});
  // A new page loading: its form is gone (the new one, if any, is reported again).
  void listen<{ id: string; loading: boolean }>("web:loaded", (e) => {
    if (!e.payload.loading || !state.available[e.payload.id]) return;
    const { [e.payload.id]: _a, ...available } = state.available;
    set({ available });
  }).catch(() => {});
}

export function usePasswords(): State {
  start();
  return useSyncExternalStore(
    (f) => (subs.add(f), () => void subs.delete(f)),
    () => state,
  );
}

const dropCaptured = (pageId: string) => {
  const { [pageId]: _c, ...captured } = state.captured;
  set({ captured });
};

// ---------- Actions ----------

/** Touch ID refused or cancelled: a short note, not an error box. */
const fail = (e: unknown) => {
  const m = errMsg(e);
  notify(/Touch ID/i.test(m) ? "Password non sbloccate" : m, /Touch ID/i.test(m) ? "info" : "err");
};

export async function copyPassword(l: Login) {
  try {
    await pwApi.copy(l.id);
    notify(`Password di ${l.name} copiata: gli appunti si svuotano tra 30 secondi`, "info", { key: "pw-copy" });
    void reloadLogins();
  } catch (e) {
    fail(e);
  }
}

export async function copyUsername(l: Login) {
  try {
    const c = await import("@tauri-apps/plugin-clipboard-manager");
    await c.writeText(l.username);
    notify(`Utente di ${l.name} copiato`, "info", { key: "pw-copy" });
  } catch (e) {
    notify(errMsg(e), "err");
  }
}

export async function revealLogin(l: Login): Promise<{ password: string; note: string } | null> {
  try {
    return await pwApi.reveal(l.id);
  } catch (e) {
    fail(e);
    return null;
  }
}

export async function fillLogin(pageId: string, l: Login) {
  try {
    await pwApi.fill(pageId, l.id);
    void reloadLogins();
  } catch (e) {
    fail(e);
  }
}

export async function saveCaptured(pageId: string) {
  dropCaptured(pageId);
  try {
    const l = await pwApi.savePending(pageId);
    notify(`Password salvata: ${l.name}`, "info", { key: "pw-saved" });
    await reloadLogins();
  } catch (e) {
    notify(errMsg(e), "err");
  }
}

export async function dismissCaptured(pageId: string, never: boolean) {
  const c = state.captured[pageId];
  dropCaptured(pageId);
  try {
    await pwApi.dismissPending(pageId, never);
    if (never && c) notify(`Non ti chiederò più di salvare le password di ${c.site}`, "info");
  } catch (e) {
    notify(errMsg(e), "err");
  }
}

export async function lockPasswords() {
  try {
    setLock(await pwApi.lock());
  } catch {
    /* outside Tauri */
  }
}

export async function unlockPasswords() {
  try {
    setLock(await pwApi.unlock());
  } catch (e) {
    fail(e);
  }
}

/** Imports a passwords CSV exported by Chrome, Safari or Firefox, chosen in a file dialog. */
export async function importCsv(): Promise<boolean> {
  try {
    const path = await open({ multiple: false, directory: false, filters: [{ name: "CSV", extensions: ["csv"] }], title: "Password esportate da Chrome, Safari o Firefox" });
    if (typeof path !== "string") return false;
    const r = await pwApi.importCsv(path);
    await reloadLogins();
    const parts = [`${r.added} aggiunte`, r.updated ? `${r.updated} aggiornate` : "", r.skipped ? `${r.skipped} già presenti o senza nome` : ""].filter(Boolean);
    notify(`Password importate: ${parts.join(", ")}. Ora elimina il file CSV: contiene le password in chiaro.`, "info");
    return true;
  } catch (e) {
    notify(errMsg(e), "err");
    return false;
  }
}

// ---------- Generator ----------

const LOWER = "abcdefghijkmnopqrstuvwxyz";
const UPPER = "ABCDEFGHJKLMNPQRSTUVWXYZ";
const DIGITS = "23456789";
const SYMBOLS = "-_.!?@#%+=";

/** A random password: letters and digits (no look-alikes such as l/1, O/0), symbols if asked; one of each kind at least. */
export function generatePassword(length = 20, symbols = true): string {
  const kinds = [LOWER, UPPER, DIGITS, ...(symbols ? [SYMBOLS] : [])];
  const all = kinds.join("");
  const rnd = (n: number) => {
    // Rejection sampling: no bias toward the first characters.
    const max = Math.floor(0x100000000 / n) * n;
    const buf = new Uint32Array(1);
    for (;;) {
      crypto.getRandomValues(buf);
      if (buf[0] < max) return buf[0] % n;
    }
  };
  const len = Math.max(length, kinds.length);
  const out = kinds.map((k) => k[rnd(k.length)]);
  while (out.length < len) out.push(all[rnd(all.length)]);
  for (let i = out.length - 1; i > 0; i--) {
    const j = rnd(i + 1);
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out.join("");
}

/** The host shown for a login: «portale.cliente.it», or "" when it is not a site. */
export const loginHost = (l: Pick<Login, "origin">) => l.origin.replace(/^https?:\/\//, "").replace(/^www\./, "");

// ---------- Opening the view ----------

/** Event to the shell: show «Password» (App.tsx). */
export const PW_EVENT = "connector:passwords";
export type PwRequest = { select?: string; create?: { url?: string; username?: string } };
let request: PwRequest | null = null;

/** Shows the «Password» view, on a login or on a new one (prefilled). */
export function openPasswords(r: PwRequest = {}) {
  request = r;
  window.dispatchEvent(new CustomEvent(PW_EVENT, { detail: r }));
}

/** The view takes the pending request, if any. */
export function takePwRequest(): PwRequest | null {
  const r = request;
  request = null;
  return r;
}
