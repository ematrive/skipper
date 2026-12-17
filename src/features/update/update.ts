/**
 * New versions from the GitHub releases, through Tauri's updater: the update is signed by the CI
 * (key in the repository's secrets) and the app installs only what its public key accepts
 * (`plugins.updater` in tauri.conf.json).
 */
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { useSyncExternalStore } from "react";
import { toAppError } from "../../lib/api";
import { monitorApi } from "../../lib/monitor";
import { getSettings, setSetting } from "../../lib/settings";

export interface ReleaseNote {
  version: string;
  date: string;
  body: string;
}

export interface ReleaseInfo {
  version: string;
  /** Bytes of the update, once the download has started (0: not known yet). */
  size: number;
  date: string;
  notes: ReleaseNote[];
}

export interface UpdateCheck {
  current: string;
  latest: ReleaseInfo | null;
  available: boolean;
}

/** The update found by the last search: the plugin downloads and installs through it. */
let found: Update | null = null;
/** The version whose bytes are already downloaded into `found`. */
let downloaded: string | null = null;

export const updateApi = {
  check: async (): Promise<UpdateCheck> => {
    const current = await getVersion();
    const u = await check();
    // Same version: the one already found keeps its downloaded bytes (a new Update has none,
    // and installing it fails with «Update.install called before Update.download»).
    if (u && found && u.version === found.version) void u.close().catch(() => {});
    else {
      void found?.close().catch(() => {});
      found = u;
      downloaded = null;
    }
    if (!u) return { current, latest: null, available: false };
    const date = (u.date ?? "").slice(0, 10);
    return { current, available: true, latest: { version: u.version, size: 0, date, notes: [{ version: u.version, date, body: u.body ?? "" }] } };
  },
  /** Downloads the update found by the last search (signature checked by the plugin), without installing it. */
  download: async (onProgress: (bytes: number, total: number) => void) => {
    const u = found;
    if (!u) throw new Error("nessun aggiornamento da scaricare: cerca di nuovo");
    if (downloaded === u.version) return u.version;
    let got = 0;
    let total = 0;
    await u.download((e) => {
      if (e.event === "Started") total = e.data.contentLength ?? 0;
      else if (e.event === "Progress") got += e.data.chunkLength;
      onProgress(got, total);
    });
    downloaded = u.version;
    return u.version;
  },
  /** Replaces the app with the downloaded version and starts it again. */
  installAndRestart: async () => {
    if (!found || downloaded !== found.version) throw new Error("aggiornamento non ancora scaricato");
    try {
      await found.install();
    } catch (e) {
      // Its bytes are gone: downloaded again (the signature is checked again too), then installed.
      if (!String(e).includes("before Update.download")) throw e;
      await found.download();
      await found.install();
    }
    // Not plugin-process' relaunch: on macOS it duplicated the Dock icon (src-tauri/src/relaunch.rs).
    await invoke("app_relaunch");
  },
};

export interface UpdateState {
  check: UpdateCheck | null;
  checking: boolean;
  error: string | null;
  /** «Più tardi»: hidden until the next start (or a newer version). */
  dismissed: string | null;
  /** The «disponibile» dialog is open. */
  open: boolean;
  /** When the last search ended (ms). */
  lastChecked: number | null;
  /** The version already downloaded and checked (in the background): installing is immediate. */
  ready: string | null;
  /** Downloading it in the background. */
  downloading: boolean;
}

let state: UpdateState = { check: null, checking: false, error: null, dismissed: null, open: false, lastChecked: null, ready: null, downloading: false };
const listeners = new Set<() => void>();
const patch = (p: Partial<UpdateState>) => {
  state = { ...state, ...p };
  listeners.forEach((l) => l());
};

export function useUpdate(): UpdateState {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => state,
  );
}

/** The version to announce, if any, not dismissed and not skipped (Impostazioni → Aggiornamenti). */
export const pendingVersion = (s: UpdateState) => {
  const v = s.check?.available ? s.check.latest?.version : undefined;
  return v && s.dismissed !== v && getSettings().updateSkipped !== v ? v : null;
};

/** «Salta questa versione»: not announced again, only the next one. */
export function skipVersion() {
  const v = state.check?.latest?.version;
  if (v) setSetting("updateSkipped", v);
  patch({ open: false });
}
export const unskipVersion = () => (setSetting("updateSkipped", null), patch({}));

export const dismissUpdate = () => patch({ dismissed: state.check?.latest?.version ?? null, open: false });
export const showUpdate = (open = true) => patch({ open });

/** ⌘K «Verifica aggiornamenti»: opens the dialog, or returns a message for a toast. */
export async function checkUpdateNow(): Promise<string | null> {
  const c = await checkUpdate();
  if (!c) return `Impossibile verificare gli aggiornamenti: ${state.error ?? "errore sconosciuto"}`;
  if (c.available) {
    patch({ dismissed: null, open: true });
    return null;
  }
  return `Skipper è aggiornato (v${c.current})`;
}

let last = 0;
/** Reads latest.json of the latest GitHub release. `minGap` skips the check if one ran recently. */
export async function checkUpdate(minGap = 0): Promise<UpdateCheck | null> {
  if (state.checking || Date.now() - last < minGap) return state.check;
  last = Date.now();
  patch({ checking: true });
  try {
    const check = await updateApi.check();
    patch({ check, checking: false, error: null, lastChecked: Date.now() });
    return check;
  } catch (e) {
    patch({ checking: false, error: toAppError(e).message, lastChecked: Date.now() });
    return null;
  }
}

const NOTIFIED_KEY = "connector:update-notified";

/**
 * The automatic search (at startup and at most once an hour, with «Cerca aggiornamenti da solo»):
 * a new version not skipped is notified once (only with the window hidden or behind, like the
 * other notifications) and, with «Scarica da solo», downloaded without installing it.
 */
export async function autoCheck(minGap = 3_600_000) {
  const s = getSettings();
  if (!s.updateAuto) return;
  const c = await checkUpdate(minGap);
  const v = c?.available ? c.latest?.version : undefined;
  if (!v || getSettings().updateSkipped === v) return;
  let notified: string | null = null;
  try {
    notified = localStorage.getItem(NOTIFIED_KEY);
  } catch {
    /* not remembered: notified again */
  }
  if (notified !== v && (await monitorApi.notifyIfBackground(`Skipper ${v} disponibile`, "Apri Skipper per vedere le novità e installarla."))) {
    try {
      localStorage.setItem(NOTIFIED_KEY, v);
    } catch {
      /* not remembered */
    }
  }
  if (getSettings().updateDownload && !state.downloading && state.ready !== v) {
    patch({ downloading: true });
    try {
      patch({ ready: await updateApi.download(() => {}), downloading: false });
    } catch {
      // Tried again at the next search; the dialog can still download it.
      patch({ downloading: false });
    }
  }
}

/** Notes of the versions after `current`, newest first. */
export function notesSince(info: ReleaseInfo, current: string): ReleaseNote[] {
  const parse = (v: string) => v.replace(/^v/, "").split("-")[0].split(".").map((p) => Number(p) || 0);
  const gt = (a: string, b: string) => {
    const [x, y] = [parse(a), parse(b)];
    for (let i = 0; i < Math.max(x.length, y.length); i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
    return false;
  };
  return info.notes.filter((n) => gt(n.version, current));
}
