import { useSyncExternalStore } from "react";
import { api, toAppError, type SyncReport, type TeamStatus } from "../../lib/api";
import { TEAM_BRAVE } from "../../lib/brave";
import { INVESTIGATIONS_CHANGED } from "../../lib/teamInvestigations";

/** Team sync state shared by the sidebar, the connection form and App. */
export interface TeamState {
  status: TeamStatus | null;
  syncing: boolean;
  lastSync: Date | null;
  error: string | null;
}

let state: TeamState = { status: null, syncing: false, lastSync: null, error: null };
const listeners = new Set<() => void>();

function patch(p: Partial<TeamState>) {
  state = { ...state, ...p };
  listeners.forEach((l) => l());
}

/** Current state outside React. */
export const teamState = () => state;

export function useTeam(): TeamState {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => state,
  );
}

export async function refreshTeamStatus(): Promise<TeamStatus | null> {
  try {
    const status = await api.teamStatus();
    patch({ status });
    return status;
  } catch {
    return null;
  }
}

/** Fired after a sync that changed local connections: App reloads the list. */
export const TEAM_SYNCED = "connector:team-synced";

export function reportChanges(r: SyncReport): number {
  return r.added.length + r.updated.length + r.removed.length;
}

/** Pulls the archive. Errors (VPN down…) end up in `state.error`; `rethrow` also throws them. */
export async function syncTeam(rethrow = false): Promise<SyncReport | null> {
  if (!state.status?.joined || state.syncing) return null;
  patch({ syncing: true });
  try {
    const r = await api.teamSync();
    patch({ syncing: false, lastSync: new Date(), error: r.errors.length ? `${r.errors.length} file non leggibili: ${r.errors.join("; ")}` : null });
    if (reportChanges(r)) window.dispatchEvent(new CustomEvent<SyncReport>(TEAM_SYNCED, { detail: r }));
    window.dispatchEvent(new CustomEvent(TEAM_BRAVE, { detail: r.brave ?? [] }));
    if (r.investigations) window.dispatchEvent(new Event(INVESTIGATIONS_CHANGED));
    return r;
  } catch (e) {
    patch({ syncing: false, error: toAppError(e).message });
    if (rethrow) throw e;
    return null;
  }
}

/** Notifies listeners of a sync done elsewhere (join). */
export function announceSync(r: SyncReport) {
  patch({ lastSync: new Date(), error: null });
  if (reportChanges(r)) window.dispatchEvent(new CustomEvent<SyncReport>(TEAM_SYNCED, { detail: r }));
}

/** "2 nuove, 1 aggiornata, 1 rimossa" */
export function describeReport(r: SyncReport): string {
  const parts: string[] = [];
  const n = (k: number, one: string, many: string) => k && parts.push(`${k} ${k === 1 ? one : many}`);
  n(r.added.length, "nuova", "nuove");
  n(r.updated.length, "aggiornata", "aggiornate");
  n(r.removed.length, "rimossa", "rimosse");
  return parts.join(", ");
}
