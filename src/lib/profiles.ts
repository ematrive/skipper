/**
 * Copy profiles: a quick copy (tables) or a mapped copy (one table, column mapping,
 * anonymisation, WHERE) saved with a name and run again with one click. Stored locally.
 */
import { invoke } from "@tauri-apps/api/core";
import { api, sqlApi, withHostKeyPrompt, type ConnectionConfig } from "./api";
import { confirmDialog } from "./dialog";
import { confirmProd } from "./prodConfirm";
import { startJob, whenJobEnds } from "./jobs";

export interface QuickProfileRequest {
  sourceSchema: string;
  targetSchema: string;
  items: { sourceTable: string; targetTable: string; keys?: null }[];
  onConflict: "update" | "skip" | "error";
  createIfMissing: boolean;
  truncate: boolean;
  disableFk: boolean;
}

export interface MappedProfileRequest {
  sourceSchema: string;
  sourceTable: string;
  filter: string | null;
  targetSchema: string;
  targetTable: string;
  columns: { source: string; target: string; rule: { type: string; value?: string } }[];
  truncate: boolean;
  disableFk: boolean;
}

export type ProfileData = { sourceId: string; targetId: string; lastRun?: { at: string; ok: boolean; rows: number; message?: string } } & (
  | { kind: "quick"; request: QuickProfileRequest }
  | { kind: "mapped"; request: MappedProfileRequest }
);

export interface CopyProfile {
  id: string;
  name: string;
  data: ProfileData;
  updatedAt: string;
}

/** The list changed (saved, deleted, ran). */
export const PROFILES_CHANGED = "connector:profiles-changed";
const changed = () => window.dispatchEvent(new Event(PROFILES_CHANGED));

export const profilesApi = {
  list: () => invoke<CopyProfile[]>("profile_list"),
  upsert: async (p: { id?: string; name: string; data: ProfileData }) => {
    let data = p.data;
    // Editing a profile from the copy dialogs: keep its last run.
    if (p.id && !("lastRun" in data)) {
      const cur = (await invoke<CopyProfile[]>("profile_list")).find((x) => x.id === p.id);
      if (cur?.data.lastRun) data = { ...data, lastRun: cur.data.lastRun };
    }
    const r = await invoke<CopyProfile>("profile_upsert", { profile: { id: p.id ?? "", name: p.name, data } });
    changed();
    return r;
  },
  remove: async (id: string) => {
    await invoke("profile_delete", { id });
    changed();
  },
};

/** Tables of a profile, as "source → target". */
export function profileTables(d: ProfileData): { source: string; target: string }[] {
  return d.kind === "quick" ? d.request.items.map((i) => ({ source: i.sourceTable, target: i.targetTable })) : [{ source: d.request.sourceTable, target: d.request.targetTable }];
}

export function describeProfile(d: ProfileData, conns: ConnectionConfig[]): string {
  const name = (id: string) => conns.find((c) => c.id === id)?.name ?? "(connessione eliminata)";
  const t = profileTables(d);
  const opts =
    d.kind === "quick"
      ? { update: "righe esistenti aggiornate", skip: "righe esistenti lasciate", error: "errore sui doppioni" }[d.request.onConflict] +
        (d.request.createIfMissing ? ", tabelle mancanti create" : "")
      : `${d.request.columns.length} colonne${d.request.columns.some((c) => c.rule.type !== "none") ? ", con anonimizzazione" : ""}${d.request.filter ? `, WHERE ${d.request.filter}` : ""}`;
  return (
    `Da ${name(d.sourceId)} · ${d.request.sourceSchema}\na ${name(d.targetId)} · ${d.request.targetSchema}\n\n` +
    t.map((x) => (x.source === x.target ? x.source : `${x.source} → ${x.target}`)).join("\n") +
    `\n\n${opts}` +
    (d.request.truncate ? "\nLe tabelle di destinazione verranno SVUOTATE prima." : "")
  );
}

/** Asks for confirmation, opens both connections and starts the copy. */
export async function runProfile(p: CopyProfile): Promise<boolean> {
  const conns = await api.listConnections();
  const d = p.data;
  const src = conns.find((c) => c.id === d.sourceId);
  const dst = conns.find((c) => c.id === d.targetId);
  if (!src || !dst) {
    await confirmDialog({ title: `Profilo «${p.name}»`, body: "Una delle due connessioni non esiste più: modifica il profilo o eliminalo.", confirmLabel: "OK" });
    return false;
  }
  const ok = dst.production
    ? await confirmProd({ action: `Eseguire «${p.name}»`, target: dst.name, detail: describeProfile(d, conns), button: "Esegui" })
    : await confirmDialog({ title: `Eseguire «${p.name}»?`, body: describeProfile(d, conns), confirmLabel: "Esegui", danger: d.request.truncate });
  if (!ok) return false;
  await withHostKeyPrompt(() => sqlApi.listSchemas(d.sourceId));
  await withHostKeyPrompt(() => sqlApi.listSchemas(d.targetId));
  window.dispatchEvent(new Event("connector:connections-changed"));
  const id = await startJob(d.kind === "quick" ? "quick_copy_start" : "copy_start", `Profilo «${p.name}»`, "rows", {
    id: d.sourceId,
    targetId: d.targetId,
    request: d.request,
  });
  whenJobEnds(id).then(async (j) => {
    if (!j) return;
    const lastRun = { at: new Date().toISOString(), ok: j.status === "done", rows: j.rows, message: j.error ?? (j.warnings || undefined) };
    // Re-read: the profile may have been edited meanwhile.
    const cur = (await profilesApi.list()).find((x) => x.id === p.id);
    if (cur) await profilesApi.upsert({ ...cur, data: { ...cur.data, lastRun } });
    if (j.status === "done") window.dispatchEvent(new CustomEvent("connector:objects-changed", { detail: { connId: d.targetId, schema: d.request.targetSchema } }));
  });
  return true;
}
