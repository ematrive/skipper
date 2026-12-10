/** Colours and the hover box shared by the views of the dashboards (Servizi MCP). */
import type { ReactNode } from "react";

/** Series and slices, in order. */
export const SERIES = ["#0284c7", "#7c3aed", "#059669", "#d97706", "#dc2626", "#0891b2", "#db2777", "#65a30d"];
export const color = (i: number) => SERIES[i % SERIES.length];

/** A named tone (`tone` of numbers and bars): red, amber, green, blue, gray. */
export const TONE_COLOR: Record<string, string> = { red: "#dc2626", amber: "#d97706", green: "#059669", blue: "#0284c7", gray: "#71717a" };
export const TONE_TEXT: Record<string, string> = { red: "text-red-600", amber: "text-amber-600", green: "text-emerald-600", blue: "text-sky-600", gray: "text-zinc-500" };

/** The box shown while hovering a chart: at (x, y) inside a `relative` parent, kept inside it. */
export function HoverBox({ x, y, w, children }: { x: number; y: number; w: number; children: ReactNode }) {
  const left = x > w / 2 ? undefined : x + 12;
  const right = x > w / 2 ? w - x + 12 : undefined;
  return (
    <div className="pointer-events-none absolute z-10 max-w-60 rounded-md border border-zinc-200 bg-white/95 px-2 py-1 text-[11px] shadow-lg dark:border-zinc-700 dark:bg-zinc-900/95" style={{ left, right, top: Math.max(4, y - 10) }}>
      {children}
    </div>
  );
}

/** A dot of a series colour. */
export const Dot = ({ c }: { c: string }) => <span className="inline-block size-2 shrink-0 rounded-sm" style={{ background: c }} />;
