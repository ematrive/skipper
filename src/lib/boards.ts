/**
 * The personal dashboards (Dashboard → the pills after «Monitoraggio»), built by the Assistente's
 * chat (src-tauri/src/mcp/boards.rs, dashboard.rs): their list kept here for every view, the one
 * chosen on the left, and their panes on the right of the side-by-side view (`board:<id>`).
 */
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { boardsApi, type Board, type BoxAlertState } from "./api";
import { openTool } from "./nav";

/** Prefix of a personal dashboard in the panes of the side-by-side view. */
export const BOARD_PREFIX = "board:";
export const boardPane = (id: string) => `${BOARD_PREFIX}${id}`;
export const boardIdOf = (pane: string | null | undefined) => (pane?.startsWith(BOARD_PREFIX) ? pane.slice(BOARD_PREFIX.length) : null);

/** A dashboard or its boxes changed (detail: the dashboard's id, or none for the list). */
export const BOARDS_EVENT = "connector:boards";

const CURRENT_KEY = "boards:current";
let boards: Board[] | null = null;
let current = (() => {
  try {
    return localStorage.getItem(CURRENT_KEY) ?? "";
  } catch {
    return "";
  }
})();
const subs = new Set<() => void>();
const changed = () => subs.forEach((f) => f());
const subscribe = (f: () => void) => (subs.add(f), () => void subs.delete(f));

/** Reads the list again (after a change by the chat or elsewhere). */
export async function reloadBoards(): Promise<Board[]> {
  try {
    boards = await boardsApi.list();
  } catch {
    boards ??= [];
  }
  changed();
  return boards;
}

/** The personal dashboards, in the pills' order (null until loaded). */
export function useBoards(): Board[] | null {
  const v = useSyncExternalStore(subscribe, () => boards);
  if (v === null) void reloadBoards();
  return v;
}

/** The dashboard shown full screen (src/features/boards/BoardPresent.tsx), or null. */
let presenting: string | null = null;
export const usePresenting = () => useSyncExternalStore(subscribe, () => presenting);
export function presentBoard(id: string | null) {
  presenting = id;
  changed();
}

/** The list as loaded now (menus built outside React). */
export const boardsNow = () => boards ?? [];

export function setBoards(v: Board[]) {
  boards = v;
  changed();
}

/** The dashboard chosen on the left: "" is «Monitoraggio». */
export const useCurrentBoard = () => useSyncExternalStore(subscribe, () => current);
export function setCurrentBoard(id: string) {
  current = id;
  try {
    localStorage.setItem(CURRENT_KEY, id);
  } catch {
    /* not remembered */
  }
  changed();
}

/** Shows a dashboard ("" for «Monitoraggio») in the Dashboard tool. */
export function openBoard(id: string) {
  setCurrentBoard(id);
  openTool("dashboard");
}

/** A dashboard or its boxes changed: the list is read again and the views showing it reload. */
export function boardsChanged(id?: string) {
  void reloadBoards();
  reloadAlerts();
  window.dispatchEvent(new CustomEvent(BOARDS_EVENT, { detail: id ?? null }));
}

/** Shows a dashboard on the right of the side-by-side view (App listens; detail: the pane id). */
export const BOARD_SIDE_EVENT = "connector:board-side";
export const openBoardSide = (id: string) => window.dispatchEvent(new CustomEvent(BOARD_SIDE_EVENT, { detail: boardPane(id) }));

/** The alerts of the boxes (src-tauri/src/mcp/board_alerts.rs), by box id; sent again on every change. */
let alerts: Record<string, BoxAlertState> | null = null;
const alertSubs = new Set<() => void>();
let alertsListening = false;
export function setAlerts(v: Record<string, BoxAlertState>) {
  alerts = v;
  alertSubs.forEach((f) => f());
}
export function reloadAlerts() {
  void boardsApi.alerts().then(setAlerts, () => {});
}
export function useBoardAlerts(): Record<string, BoxAlertState> {
  const v = useSyncExternalStore(
    (f) => (alertSubs.add(f), () => void alertSubs.delete(f)),
    () => alerts,
  );
  if (!alertsListening) {
    alertsListening = true;
    reloadAlerts();
    void listen<Record<string, BoxAlertState>>("board-alerts", ({ payload }) => setAlerts(payload)).catch(() => {});
  }
  return v ?? EMPTY;
}
const EMPTY: Record<string, BoxAlertState> = {};
/** The dashboards with an alert that holds now (the red dot). */
export function alertBoards(a: Record<string, BoxAlertState>): Set<string> {
  return new Set(Object.values(a).filter((s) => s.active).map((s) => s.board));
}
