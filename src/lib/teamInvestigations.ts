/**
 * Investigations still open that colleagues opened on the servers shared with the team (they
 * arrive with the team sync): the sidebar shows how many on each server. Reloaded when the
 * investigations change (dialog, agents, sync); the listeners start with the first subscriber.
 */
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { investigationApi, type AgentEvent, type Investigation } from "./api";

export const INVESTIGATIONS_CHANGED = "connector:investigations-changed";

/** By server id, newest first. */
let state: Record<string, Investigation[]> = {};
const listeners = new Set<() => void>();
let started = false;

function load() {
  void investigationApi.list().then(
    (l) => {
      const next: Record<string, Investigation[]> = {};
      for (const i of l) if (i.remote && i.status === "aperta") (next[i.serverId] ??= []).push(i);
      state = next;
      listeners.forEach((f) => f());
    },
    () => {},
  );
}

export function useTeamInvestigations(): Record<string, Investigation[]> {
  return useSyncExternalStore(
    (l) => {
      if (!started) {
        started = true;
        load();
        window.addEventListener(INVESTIGATIONS_CHANGED, load);
        // An agent closed, resumed or noted one: lists and the open dialog reload.
        void listen<AgentEvent>("agent-event", ({ payload }) => {
          if (payload.type === "investigation") window.dispatchEvent(new Event(INVESTIGATIONS_CHANGED));
        }).catch(() => {});
      }
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => state,
  );
}

export const teamInvestigationsTitle = (l: Investigation[]) =>
  `${l.length === 1 ? "Un'indagine aperta" : `${l.length} indagini aperte`} dai colleghi:\n${l.map((i) => `• ${i.title}${i.by ? ` (${i.by})` : ""}`).join("\n")}\nClic: apre ${l.length === 1 ? "l'indagine" : "la più recente"}`;
