/**
 * Where passwordless sudo is on: the grants of this Mac (from the backend and its events) and
 * the notices of colleagues (from the team sync). Shared by the sidebar, the red bar and the
 * terminal; the listeners start with the first subscriber.
 */
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { braveApi, type AgentEvent, type BraveNotice, type BraveStatus } from "./api";

export const TEAM_BRAVE = "connector:team-brave";

interface BraveState {
  /** Switched on from this Mac (or taken over), by server id. */
  mine: Record<string, BraveStatus>;
  /** Switched on by colleagues, by server id. */
  team: Record<string, BraveNotice>;
}

let state: BraveState = { mine: {}, team: {} };
const listeners = new Set<() => void>();
let started = false;

function patch(p: Partial<BraveState>) {
  state = { ...state, ...p };
  listeners.forEach((l) => l());
}

function start() {
  if (started) return;
  started = true;
  void braveApi.list().then((l) => patch({ mine: Object.fromEntries(l.map((s) => [s.serverId, s])) }), () => {});
  void listen<AgentEvent>("agent-event", ({ payload: ev }) => {
    if (ev.type !== "brave") return;
    const id = ev.status.serverId;
    const mine = { ...state.mine };
    if (ev.status.active) return patch({ mine: { ...mine, [id]: ev.status } });
    delete mine[id];
    // Revoked or expired here: the backend has already withdrawn our notice from the team archive,
    // but the last sync still holds it, and until the next one it showed as a colleague's (with
    // our own name). A colleague's real notice on the same server comes back at the next sync.
    const { [id]: _, ...team } = state.team;
    patch({ mine, team });
  });
  window.addEventListener(TEAM_BRAVE, (e) => patch({ team: Object.fromEntries((e as CustomEvent<BraveNotice[]>).detail.map((n) => [n.serverId, n])) }));
}

export function useBrave(): BraveState {
  return useSyncExternalStore(
    (l) => {
      start();
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => state,
  );
}

const live = (until: string | null | undefined, now = Date.now()) => !!until && Date.parse(until) > now;

/** What a server shows: a grant of this Mac first, else a colleague's notice. */
export function braveOn(s: BraveState, serverId: string): { mine: boolean; until: string; by: string | null; reason: string | null; services: boolean } | null {
  const m = s.mine[serverId];
  if (m && live(m.until)) return { mine: true, until: m.until!, by: m.by, reason: m.reason, services: m.scope === "services" };
  const t = s.team[serverId];
  if (t && live(t.until)) return { mine: false, until: t.until, by: t.by, reason: t.reason, services: t.scope === "services" };
  return null;
}

export const braveTitle = (b: NonNullable<ReturnType<typeof braveOn>>) =>
  `sudo senza password (modalità brave${b.services ? ", solo servizi" : ""}) attivo fino alle ${new Date(b.until).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" })}${b.mine ? "" : `, acceso da ${b.by ?? "un collega"}`}${b.reason ? ` · motivo: ${b.reason}` : ""}`;
