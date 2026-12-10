import { useEffect, useState, type ReactNode } from "react";
import { monitorApi } from "./monitor";

const FILL = ["fill-emerald-500", "fill-amber-500", "fill-red-600"];
const EMPTY = "fill-zinc-200 dark:fill-zinc-800";
const LABEL = ["ok", "attenzione", "problemi"];

/** Worst level per hour of an id (a server includes its resources), refreshed when `version` changes. */
function useLevels(id: string, days: number, version: unknown): Map<number, number> | null {
  const [levels, setLevels] = useState<Map<number, number> | null>(null);
  useEffect(() => {
    let live = true;
    monitorApi
      .levels(id, days)
      .then((rows) => live && setLevels(new Map(rows)))
      .catch(() => live && setLevels(new Map()));
    return () => {
      live = false;
    };
  }, [id, days, version]);
  return levels;
}

const hourStart = (d: Date) => Math.floor(d.getTime() / 3_600_000) * 3600;
const fmt = (ts: number) => new Date(ts * 1000).toLocaleString("it", { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

/** Last 30 days × 24 hours of a server: one column per day, one row per hour (local time); summary and `children` on the right. */
export function StatusHeatmap({ id, days = 30, version, maintenanceUntil, children }: { id: string; days?: number; version?: unknown; maintenanceUntil?: number | null; children?: ReactNode }) {
  const levels = useLevels(id, days, version);
  const cell = 6;
  const gap = 1;
  const left = 18;
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const cols = Array.from({ length: days }, (_, i) => {
    const d = new Date(today);
    d.setDate(d.getDate() - (days - 1 - i));
    return d;
  });
  const width = left + days * (cell + gap);
  const height = 24 * (cell + gap) + 12;
  const now = Date.now() / 1000;
  const counts = [0, 0, 0];
  levels?.forEach((l) => (counts[l] += 1));
  const total = counts[0] + counts[1] + counts[2];
  return (
    <div className="flex flex-wrap items-start gap-x-5 gap-y-2">
      <svg width={width} height={height} role="img" aria-label={`Stato degli ultimi ${days} giorni`} className="block max-w-full">
        {[0, 6, 12, 18].map((h) => (
          <text key={h} x={0} y={h * (cell + gap) + cell} className="fill-zinc-400 text-[8px]">
            {h}
          </text>
        ))}
        {cols.map((d, c) => (
          <g key={c}>
            {Array.from({ length: 24 }, (_, h) => {
              const t = new Date(d);
              t.setHours(h);
              const ts = hourStart(t);
              const l = levels?.get(ts);
              const future = ts > now;
              return (
                <rect
                  key={h}
                  x={left + c * (cell + gap)}
                  y={h * (cell + gap)}
                  width={cell}
                  height={cell}
                  rx={1.5}
                  className={future ? "fill-transparent" : l != null ? FILL[l] : EMPTY}
                >
                  {!future && <title>{`${fmt(ts)}: ${l != null ? LABEL[l] : "nessun controllo"}`}</title>}
                </rect>
              );
            })}
            {/* «13/11» is about 4 columns wide: the first day only when the first Monday is far enough. */}
            {(d.getDay() === 1 || (c === 0 && cols.findIndex((x) => x.getDay() === 1) >= 4)) && c <= days - 4 && (
              <text x={left + c * (cell + gap)} y={height - 1} className="fill-zinc-400 text-[8px]">
                {d.getDate()}/{d.getMonth() + 1}
              </text>
            )}
          </g>
        ))}
      </svg>
      <div className="min-w-60 flex-1 space-y-1.5">
      <div className="flex flex-wrap items-center gap-x-3 text-xs text-zinc-500">
        {total > 0 ? (
          <>
            <span>{Math.round((counts[0] / total) * 1000) / 10}% delle ore senza problemi</span>
            {counts[1] > 0 && <span className="text-amber-600">{counts[1]} h attenzione</span>}
            {counts[2] > 0 && <span className="text-red-600">{counts[2]} h problemi</span>}
          </>
        ) : (
          levels && <span>Nessun controllo registrato: la heatmap si riempie con il monitoraggio.</span>
        )}
        {maintenanceUntil && maintenanceUntil > now && <span className="text-sky-600">in manutenzione fino a {fmt(maintenanceUntil)}</span>}
      </div>
      <div className="flex flex-wrap items-center gap-x-3 text-[11px] text-zinc-500">
        {LABEL.map((l, i) => (
          <span key={l} className="flex items-center gap-1">
            <svg width={cell} height={cell} className="shrink-0"><rect width={cell} height={cell} rx={1.5} className={FILL[i]} /></svg>
            {l}
          </span>
        ))}
        <span className="flex items-center gap-1">
          <svg width={cell} height={cell} className="shrink-0"><rect width={cell} height={cell} rx={1.5} className={EMPTY} /></svg>
          nessun controllo
        </span>
      </div>
      {children}
      </div>
    </div>
  );
}

/** Last 24 hours in 24 cells, for lists (Home, Dashboard). */
export function StatusStrip({ id, version }: { id: string; version?: unknown }) {
  const levels = useLevels(id, 1, version);
  const end = hourStart(new Date());
  if (!levels || !levels.size) return null;
  return (
    <svg width={24 * 4} height={8} className="block shrink-0" role="img" aria-label="Stato delle ultime 24 ore">
      {Array.from({ length: 24 }, (_, i) => {
        const ts = end - (23 - i) * 3600;
        const l = levels.get(ts);
        return (
          <rect key={i} x={i * 4} y={0} width={3} height={8} rx={1} className={l != null ? FILL[l] : EMPTY}>
            <title>{`${fmt(ts)}: ${l != null ? LABEL[l] : "nessun controllo"}`}</title>
          </rect>
        );
      })}
    </svg>
  );
}
