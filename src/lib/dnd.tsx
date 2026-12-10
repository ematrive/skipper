/**
 * Drag & drop of tables / rows between connections, with pointer events (not HTML5 DnD:
 * Tauri's window drag-drop handling intercepts native drags, and a custom ghost is nicer).
 *
 * Drop targets are plain elements carrying data attributes, found with elementFromPoint:
 *   data-drop-conn="<id>"  [data-drop-schema="<schema>"]  [data-drop-table="<table>"]
 *   [data-drop-pane="<pane>"]  the pane it is in (side-by-side view of one connection)
 *   data-drop-spring       hovering ~700 ms switches to that connection's workspace
 */
import { useSyncExternalStore } from "react";
import type { Cell } from "./api";

/** `pane`: the workspace pane the drag started in (side-by-side view of one connection). */
export type DragPayload =
  | { kind: "tables"; connId: string; schema: string; tables: string[]; pane?: string }
  | { kind: "rows"; connId: string; schema: string; table: string; keys: Record<string, Cell>[]; pane?: string };

export interface DropTarget {
  connId: string;
  schema?: string;
  table?: string;
  /** Pane it is in (data-drop-pane): the same connection on both sides lights only the one under the pointer. */
  pane?: string;
}

interface DragState {
  payload: DragPayload;
  label: string;
  x: number;
  y: number;
  over: DropTarget | null;
  /** The target under the pointer accepts the payload. */
  valid: boolean;
}

let state: DragState | null = null;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());

export function useDrag(): DragState | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => state,
  );
}

type DropHandler = (payload: DragPayload, target: DropTarget) => void;
let onDrop: DropHandler | null = null;
let onSpring: ((connId: string) => void) | null = null;
/** Ids of connections that cannot receive data (Redis). */
let rejects: (connId: string) => boolean = () => false;

/** Set once by the app shell. */
export function setDropHandlers(h: { drop: DropHandler; spring: (connId: string) => void; rejects: (connId: string) => boolean }) {
  onDrop = h.drop;
  onSpring = h.spring;
  rejects = h.rejects;
}

export function payloadLabel(p: DragPayload): string {
  if (p.kind === "rows") return `${p.keys.length} ${p.keys.length === 1 ? "riga" : "righe"} di ${p.table}`;
  return p.tables.length === 1 ? p.tables[0] : `${p.tables.length} tabelle`;
}

export function accepts(p: DragPayload, t: DropTarget): boolean {
  if (rejects(t.connId)) return false;
  if (t.connId !== p.connId) return true;
  // Same connection: only onto a different table.
  if (!t.table) return false;
  const src = p.kind === "rows" ? [p.table] : p.tables;
  return src.length === 1 && (t.table !== src[0] || (t.schema ?? p.schema) !== p.schema);
}

function targetAt(x: number, y: number): { target: DropTarget; spring: boolean } | null {
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop-conn]");
  if (!el) return null;
  const d = el.dataset;
  return { target: { connId: d.dropConn!, schema: d.dropSchema || undefined, table: d.dropTable || undefined, pane: d.dropPane || undefined }, spring: "dropSpring" in d };
}

const same = (a: DropTarget | null, b: DropTarget | null) => a?.connId === b?.connId && a?.schema === b?.schema && a?.table === b?.table && (a?.pane || "") === (b?.pane || "");

/**
 * Call from onPointerDown of a drag source. The drag only starts after the pointer moves
 * a few pixels, so plain clicks keep working. `get` builds the payload at that moment.
 */
export function beginDrag(e: React.PointerEvent, get: () => DragPayload | null) {
  if (e.button !== 0) return;
  const x0 = e.clientX;
  const y0 = e.clientY;
  let started = false;
  let springTimer: number | undefined;
  let springConn: string | null = null;

  const move = (ev: PointerEvent) => {
    if (!started) {
      if (Math.hypot(ev.clientX - x0, ev.clientY - y0) < 6) return;
      const payload = get();
      if (!payload) return cleanup();
      started = true;
      // WebKit extends a text selection over everything the pointer crosses.
      window.getSelection()?.removeAllRanges();
      document.body.classList.add("dnd-active");
      state = { payload, label: payloadLabel(payload), x: ev.clientX, y: ev.clientY, over: null, valid: false };
    }
    if (!state) return;
    const hit = targetAt(ev.clientX, ev.clientY);
    const over = hit?.target ?? null;
    if (!same(over, state.over)) {
      window.clearTimeout(springTimer);
      springConn = null;
      if (hit?.spring && over && over.connId !== state.payload.connId && !rejects(over.connId)) {
        springConn = over.connId;
        springTimer = window.setTimeout(() => springConn && onSpring?.(springConn), 700);
      }
    }
    state = { ...state, x: ev.clientX, y: ev.clientY, over, valid: !!over && accepts(state.payload, over) };
    emit();
  };

  /** The click that follows pointerup must not reach the element under the pointer. */
  const swallowClick = (ms: number) => {
    const stop = (ev: Event) => ev.stopPropagation();
    window.addEventListener("click", stop, { capture: true, once: true });
    window.setTimeout(() => window.removeEventListener("click", stop, { capture: true }), ms);
  };

  const up = () => {
    const s = state;
    cleanup();
    if (!started) return;
    swallowClick(50);
    if (s?.over && s.valid) onDrop?.(s.payload, s.over);
  };

  const key = (ev: KeyboardEvent) => {
    if (ev.key !== "Escape") return;
    ev.preventDefault();
    ev.stopPropagation();
    // Cancelled mid-drag: the button is still down, its release must not click.
    if (started) {
      const release = () => swallowClick(50);
      window.addEventListener("pointerup", release, { once: true });
      window.setTimeout(() => window.removeEventListener("pointerup", release), 30_000);
    }
    cleanup();
  };

  function cleanup() {
    window.removeEventListener("selectstart", noSelect, true);
    window.removeEventListener("dragstart", noSelect, true);
    window.clearTimeout(springTimer);
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", cleanup);
    window.removeEventListener("keydown", key, true);
    document.body.classList.remove("dnd-active");
    if (state) {
      state = null;
      emit();
    }
  }

  // While the button is down on a drag source: no text selection, no native drag.
  const noSelect = (ev: Event) => ev.preventDefault();
  window.addEventListener("selectstart", noSelect, true);
  window.addEventListener("dragstart", noSelect, true);
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
  window.addEventListener("pointercancel", cleanup);
  window.addEventListener("keydown", key, true);
}

/** Classes for a drop target: highlighted while a drag hovers it (`quiet`: no hint before,
 * `area`: outline instead of a filled background). */
export function dropClass(drag: DragState | null, t: DropTarget, production?: boolean, quiet?: boolean, area?: boolean): string {
  if (!drag) return "";
  const hovering = same(drag.over, t);
  if (!accepts(drag.payload, t)) return t.table || t.schema ? "" : "opacity-40";
  if (!hovering) return quiet ? "" : "ring-1 ring-sky-400/40 ring-inset";
  // Large areas (a whole table view, the object list): outline only.
  if (area) return production ? "ring-4 ring-red-500 ring-inset" : "ring-4 ring-sky-500 ring-inset";
  return production ? "!bg-red-600 !text-white ring-2 ring-red-400" : "!bg-sky-600 !text-white ring-2 ring-sky-300";
}

/** Floating label that follows the pointer. */
export function DragGhost() {
  const d = useDrag();
  if (!d) return null;
  return (
    <div
      className={`pointer-events-none fixed z-[60] flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium shadow-lg ${
        d.valid ? "bg-sky-600 text-white" : "bg-zinc-800 text-zinc-100 dark:bg-zinc-200 dark:text-zinc-900"
      }`}
      style={{ left: d.x + 14, top: d.y + 10 }}
    >
      <span>{d.payload.kind === "rows" ? "≡" : "▦"}</span>
      {d.label}
      <span className="opacity-70">{d.valid ? "→ rilascia per copiare" : d.over ? "· qui no" : "· trascina su una connessione"}</span>
    </div>
  );
}
