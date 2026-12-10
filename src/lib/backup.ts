/**
 * «Backup e migrazione» (src-tauri/src/backup.rs): the interface preferences go in the backup
 * too. Every localStorage key does, except the ones of this Mac only: the session (what was open),
 * notices already seen, local paths, the install id. New keys are included by default.
 */
import { invoke } from "@tauri-apps/api/core";

const LOCAL_ONLY = [
  /^connector:session/,
  /^connector:recent$/,
  /^connector:sections$/,
  /^connector:right-tabs$/,
  /^connector:lastSeenVersion$/,
  /^connector:update-notified$/,
  /^connector:installId$/,
  /^connector:texts:(recent|active)$/,
  /^skipper:rdp-dest:/,
  /^skipper:guide-.*-seen$/,
];

export const portableKey = (k: string) => !LOCAL_ONLY.some((re) => re.test(k));

/** The preferences to put in a backup. */
export function uiSnapshot(): Record<string, string> {
  const out: Record<string, string> = {};
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      const v = k === null ? null : localStorage.getItem(k);
      if (k !== null && v !== null && portableKey(k)) out[k] = v;
    }
  } catch {
    /* storage not available */
  }
  return out;
}

/** A backup's preferences in place of these (the ones of this Mac only stay). */
export function applyUi(ui: Record<string, string>) {
  try {
    const old: string[] = [];
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (k !== null && portableKey(k)) old.push(k);
    }
    for (const k of old) localStorage.removeItem(k);
    for (const [k, v] of Object.entries(ui)) if (portableKey(k)) localStorage.setItem(k, v);
  } catch {
    /* storage not available */
  }
}

export interface BackupSummary {
  servers: number;
  resources: number;
  webPages: number;
  logins: number;
  notes: number;
  secrets: number;
  uiKeys: number;
  version: string;
  created: string;
  warnings: string[];
}

export const MIN_PASSPHRASE = 10;
export const BACKUP_EXT = "skipper-backup";

export const backupApi = {
  export: (path: string, passphrase: string) => invoke<BackupSummary>("backup_export", { path, passphrase, ui: uiSnapshot() }),
  inspect: (path: string, passphrase: string) => invoke<BackupSummary>("backup_inspect", { path, passphrase }),
  restore: (path: string, passphrase: string) => invoke<void>("backup_restore", { path, passphrase }),
  relaunch: () => invoke<void>("backup_relaunch"),
  takeUi: () => invoke<Record<string, string> | null>("backup_take_ui"),
};

/** After the restart of a restore: the backup's preferences, then the interface again with them. */
export async function applyRestoredUi() {
  const ui = await backupApi.takeUi().catch(() => null);
  if (!ui) return;
  applyUi(ui);
  location.reload();
}

/** «12 server, 40 risorse, …» */
export function describe(s: BackupSummary): string {
  const n = (v: number, one: string, many: string) => `${v} ${v === 1 ? one : many}`;
  return [n(s.servers, "server", "server"), n(s.resources, "risorsa", "risorse"), n(s.webPages, "pagina web", "pagine web"), n(s.logins, "voce di Password", "voci di Password"), n(s.notes ?? 0, "nota", "note"), n(s.secrets, "segreto", "segreti")].join(", ");
}
