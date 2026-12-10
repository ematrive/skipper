/**
 * Tabs of the right side of «Affianca» (like tmux windows): several pages kept open on the right,
 * one shown at a time. A tab is a pane id: a server, `<id>~2` (the server on the left a second
 * time), `local`, `web:<id>`, `board:<id>` (a personal dashboard) or `tool:<name>`.
 */
import { useSyncExternalStore } from "react";
import { SPLIT_TOOLS, toolOfPane } from "./toolPanes";

const SECTION_LABELS: Record<string, string> = { home: "Panoramica", files: "File", terminal: "Terminale", host: "Host", logs: "Log", docker: "Docker", timeline: "Timeline", api: "API" };

export interface LabelCtx {
  servers: { id: string; name: string }[];
  resources: { id: string; name: string }[];
  webPages: { id: string; name: string }[];
  sections: Record<string, string>;
  /** Personal dashboards (`board:<id>`). */
  boards?: { id: string; name: string }[];
}

/** Title of a pane: «Initech · Terminale», «Initech (2) · File», «Questo Mac», a web page, a tool. */
export function paneLabel(pane: string, ctx: LabelCtx): string {
  if (pane === "local") return "Questo Mac";
  if (pane.startsWith("web:")) return ctx.webPages.find((p) => p.id === pane.slice(4))?.name ?? "Pagina web";
  if (pane.startsWith("board:")) return ctx.boards?.find((b) => b.id === pane.slice(6))?.name ?? "Dashboard";
  const tool = toolOfPane(pane);
  if (tool) return SPLIT_TOOLS.find((t) => t.id === tool)!.label;
  const srv = ctx.servers.find((s) => s.id === pane.replace(/~2$/, ""));
  if (!srv) return "?";
  const name = pane.endsWith("~2") ? `${srv.name} (2)` : srv.name;
  const sec = ctx.sections[pane] ?? "home";
  const what = SECTION_LABELS[sec] ?? ctx.resources.find((r) => r.id === sec)?.name;
  return what ? `${name} · ${what}` : name;
}

/** The server of a pane (also for a second copy), else null. */
export const paneServerId = (pane: string) => (pane === "local" || pane.startsWith("web:") || pane.startsWith("board:") || toolOfPane(pane) ? null : pane.replace(/~2$/, ""));

// ---------- names given to the tabs (double click or «Rinomina…»), by pane id, on this Mac ----------

const NAMES_KEY = "connector:right-tab-names";
const readNames = (): Record<string, string> => {
  try {
    return JSON.parse(localStorage.getItem(NAMES_KEY) ?? "{}") as Record<string, string>;
  } catch {
    return {};
  }
};
let names = readNames();
const nameSubs = new Set<() => void>();
// Renamed in another window (⌘⇧N).
const syncNames = () => {
  const n = readNames();
  if (JSON.stringify(n) === JSON.stringify(names)) return;
  names = n;
  nameSubs.forEach((f) => f());
};
if (typeof window !== "undefined") {
  window.addEventListener("storage", (e) => e.key === NAMES_KEY && syncNames());
  window.addEventListener("focus", syncNames);
}

/** The name given to a tab (a second copy `<id>~2` has its own), else undefined. */
export const tabName = (pane: string): string | undefined => names[pane];

/** Renames a tab; an empty name goes back to the automatic one. */
export function setTabName(pane: string, name: string) {
  const n = name.trim();
  const { [pane]: _old, ...rest } = names;
  names = n ? { ...rest, [pane]: n } : rest;
  try {
    localStorage.setItem(NAMES_KEY, JSON.stringify(names));
  } catch {
    /* not persisted */
  }
  nameSubs.forEach((f) => f());
}

export function useTabNames(): Record<string, string> {
  return useSyncExternalStore(
    (f) => (nameSubs.add(f), () => void nameSubs.delete(f)),
    () => names,
  );
}
