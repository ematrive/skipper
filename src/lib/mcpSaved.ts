/**
 * «Servizi MCP» from elsewhere: the server whose dashboard is shown (chosen in the sidebar
 * folder, remembered), a box run from ⌘K, and the list of servers changed in Impostazioni.
 * Kept out of McpView, which is loaded only when it opens.
 */
import { useSyncExternalStore } from "react";
import { openTool } from "./nav";

export const MCP_RUN_EVENT = "connector:mcp-run";
let pending: string | null = null;

/** Runs a box (saved call) of a dashboard: its server's page opens on it. */
export function runSavedCall(id: string) {
  pending = id;
  openTool("mcp");
  window.dispatchEvent(new CustomEvent(MCP_RUN_EVENT));
}

/** The saved call asked, once. */
export function takeSavedCall(): string | null {
  const id = pending;
  pending = null;
  return id;
}

/** The list of servers changed (Impostazioni): «Servizi MCP», always mounted, reads it again. */
export const MCP_SERVERS_EVENT = "connector:mcp-servers";
export const mcpServersChanged = () => window.dispatchEvent(new CustomEvent(MCP_SERVERS_EVENT));

const KEY = "connector:mcp:current";
let current: string | null = (() => {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
})();
const listeners = new Set<() => void>();

export function setMcpCurrent(id: string) {
  current = id;
  try {
    localStorage.setItem(KEY, id);
  } catch {
    /* not remembered */
  }
  listeners.forEach((l) => l());
}

/** The server shown in «Servizi MCP». */
export const useMcpCurrent = () =>
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => current,
  );

/** Opens the dashboard of a server. */
export function openMcpServer(id: string) {
  setMcpCurrent(id);
  openTool("mcp");
}
