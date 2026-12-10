import { useLayoutEffect, useMemo, useRef, useState } from "react";
import type { Cell, ResultSet } from "../../lib/api";
import { useTheme } from "../../lib/theme";

/**
 * Chart of a query result: lines over a date (or number) column, horizontal bars over a text column.
 * Up to 4 numeric series; categorical slots validated for both themes (dataviz palette, adjacent pairs).
 * The light slots 3–4 are under 3:1 on white: legend, end labels and the table view are the relief.
 */
export const SERIES = {
  light: ["#2a78d6", "#eb6834", "#1baf7a", "#eda100"],
  dark: ["#3987e5", "#d95926", "#199e70", "#c98500"],
};
export const MAX_SERIES = 4;
const MAX_BARS = 60;

type Kind = "number" | "time" | "text";

const cellText = (c: Cell): string | null => c;
const NUM = /^-?\d+(\.\d+)?([eE][+-]?\d+)?$/;
const TIME = /^\d{4}-\d{2}-\d{2}([ T]\d{2}:\d{2}(:\d{2}(\.\d+)?)?)?(Z|[+-]\d{2}:?\d{2})?$/;
const toTime = (s: string) => Date.parse(s.length === 10 ? `${s}T00:00:00` : s.replace(" ", "T"));

/** What each column holds, from its non-null values (up to 500 rows). */
export function columnKinds(rs: ResultSet): Kind[] {
  return rs.columns.map((_, i) => {
    let n = 0;
    let num = true;
    let time = true;
    for (const row of rs.rows.slice(0, 500)) {
      const v = cellText(row[i])?.trim();
      if (v == null || v === "") continue;
      n++;
      if (num && !NUM.test(v)) num = false;
      if (time && !(TIME.test(v) && !Number.isNaN(toTime(v)))) time = false;
      if (!num && !time) break;
    }
    if (!n) return "text";
    return time ? "time" : num ? "number" : "text";
  });
}

const ID = /^id$|_id$/i;

/** Default axes: x = first date column, else first text column, else the first number; y = the other numbers (not ids). */
export function defaultAxes(kinds: Kind[], names: string[] = []): { x: number; ys: number[] } {
  let x = kinds.indexOf("time");
  if (x < 0) x = kinds.indexOf("text");
  if (x < 0) x = kinds.indexOf("number");
  const ys = kinds
    .map((k, i) => (k === "number" && i !== x && !ID.test(names[i] ?? "") ? i : -1))
    .filter((i) => i >= 0)
    .slice(0, MAX_SERIES);
  return { x, ys };
}

export function chartable(rs: ResultSet): boolean {
  if (!rs.columns.length || rs.rows.length < 1) return false;
  return defaultAxes(columnKinds(rs), rs.columns.map((c) => c.name)).ys.length > 0;
}

export function niceTicks(min: number, max: number, count = 5): number[] {
  if (min === max) max = min + 1;
  const raw = (max - min) / count;
  const p = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * p).find((s) => s >= raw) ?? 10 * p;
  const out: number[] = [];
  for (let v = Math.floor(min / step) * step; v <= max + step * 1e-9; v += step) out.push(Math.round(v / step) * step);
  if (out[out.length - 1] < max) out.push(out[out.length - 1] + step);
  return out;
}

export const fmtNum = (v: number) =>
  Math.abs(v) >= 1e6 ? `${+(v / 1e6).toFixed(1)}M` : Math.abs(v) >= 1e4 ? `${+(v / 1e3).toFixed(1)}k` : v.toLocaleString("it", { maximumFractionDigits: 2 });
export const fmtFull = (v: number) => v.toLocaleString("it", { maximumFractionDigits: 4 });

export function useWidth<T extends HTMLElement>(): [React.RefObject<T | null>, number] {
  const ref = useRef<T>(null);
  const [w, setW] = useState(0);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setW(el.clientWidth));
    ro.observe(el);
    setW(el.clientWidth);
    return () => ro.disconnect();
  }, []);
  return [ref, w];
}

export function ResultChart({ result }: { result: ResultSet }) {
  const kinds = useMemo(() => columnKinds(result), [result]);
  const def = useMemo(() => defaultAxes(kinds, result.columns.map((c) => c.name)), [kinds, result.columns]);
  const [x, setX] = useState(def.x);
  const [ys, setYs] = useState<number[]>(def.ys);
  const key = result.columns.map((c) => c.name).join("\u0000");
  const [seen, setSeen] = useState(key);
  if (seen !== key) {
    // New result with different columns: back to the defaults.
    setSeen(key);
    setX(def.x);
    setYs(def.ys);
  }
  const { resolved } = useTheme();
  const colors = SERIES[resolved];
  const numeric = kinds.map((k, i) => (k === "number" ? i : -1)).filter((i) => i >= 0);
  const xKind = kinds[x] ?? "text";
  const series = ys.filter((i) => i !== x && kinds[i] === "number");

  const toggleY = (i: number) => setYs((cur) => (cur.includes(i) ? cur.filter((c) => c !== i) : cur.length >= MAX_SERIES ? cur : [...cur, i]));

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-zinc-200 px-2 py-1 text-xs dark:border-zinc-800">
        <label className="flex items-center gap-1 text-zinc-500">
          asse X
          <select className="field w-auto py-0.5 text-xs" value={x} onChange={(e) => setX(Number(e.target.value))}>
            {result.columns.map((c, i) => (
              <option key={i} value={i}>
                {c.name} {kinds[i] === "time" ? "(data)" : kinds[i] === "number" ? "(numero)" : ""}
              </option>
            ))}
          </select>
        </label>
        <span className="text-zinc-500">valori</span>
        {numeric
          .filter((i) => i !== x)
          .map((i) => {
            const slot = series.indexOf(i);
            const on = slot >= 0;
            return (
              <label key={i} className={`flex items-center gap-1 ${!on && series.length >= MAX_SERIES ? "opacity-50" : ""}`} title={!on && series.length >= MAX_SERIES ? `Al massimo ${MAX_SERIES} serie` : undefined}>
                <input type="checkbox" checked={on} disabled={!on && series.length >= MAX_SERIES} onChange={() => toggleY(i)} />
                {on && <span className="inline-block h-2.5 w-2.5 rounded-sm" style={{ background: colors[slot] }} />}
                {result.columns[i].name}
              </label>
            );
          })}
        {!numeric.filter((i) => i !== x).length && <span className="text-zinc-500">nessuna colonna numerica</span>}
      </div>
      <div className="min-h-0 flex-1 overflow-auto p-3">
        {!series.length ? (
          <p className="text-sm text-zinc-500">Scegli almeno una colonna numerica da disegnare.</p>
        ) : xKind === "text" ? (
          <BarChart result={result} x={x} series={series} colors={colors} />
        ) : (
          <LineChart result={result} x={x} xTime={xKind === "time"} series={series} colors={colors} />
        )}
      </div>
    </div>
  );
}

function Legend({ names, colors }: { names: string[]; colors: string[] }) {
  if (names.length < 2) return null;
  return (
    <div className="mb-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-zinc-600 dark:text-zinc-400">
      {names.map((n, i) => (
        <span key={n} className="flex items-center gap-1.5">
          <span className="inline-block h-0.5 w-4 rounded" style={{ background: colors[i], height: 3 }} />
          {n}
        </span>
      ))}
    </div>
  );
}

function LineChart({ result, x, xTime, series, colors }: { result: ResultSet; x: number; xTime: boolean; series: number[]; colors: string[] }) {
  const [ref, width] = useWidth<HTMLDivElement>();
  const [hover, setHover] = useState<number | null>(null);
  const pts = useMemo(() => {
    const rows = result.rows
      .map((r) => {
        const xv = cellText(r[x]);
        const xn = xv == null ? NaN : xTime ? toTime(xv) : Number(xv);
        return { x: xn, label: xv ?? "", ys: series.map((i) => (cellText(r[i]) == null ? null : Number(cellText(r[i])))) };
      })
      .filter((p) => !Number.isNaN(p.x));
    rows.sort((a, b) => a.x - b.x);
    return rows;
  }, [result, x, xTime, series]);
  const names = series.map((i) => result.columns[i].name);
  const height = 320;
  const m = { top: 8, right: names.length > 1 ? 96 : 16, bottom: 28, left: 56 };
  const w = Math.max(200, width);
  const iw = w - m.left - m.right;
  const ih = height - m.top - m.bottom;
  if (!pts.length) return <p className="text-sm text-zinc-500">Nessuna riga con un valore valido sull'asse X.</p>;
  const all = pts.flatMap((p) => p.ys.filter((v): v is number => v != null && Number.isFinite(v)));
  const yTicks = niceTicks(Math.min(0, ...all), Math.max(0, ...all));
  const y0 = yTicks[0];
  const y1 = yTicks[yTicks.length - 1];
  const x0 = pts[0].x;
  const x1 = pts[pts.length - 1].x === x0 ? x0 + 1 : pts[pts.length - 1].x;
  const sx = (v: number) => m.left + ((v - x0) / (x1 - x0)) * iw;
  const sy = (v: number) => m.top + (1 - (v - y0) / (y1 - y0)) * ih;
  const span = x1 - x0;
  const fmtX = (v: number) =>
    !xTime
      ? fmtNum(v)
      : span > 2 * 86400000
        ? new Date(v).toLocaleDateString("it", { day: "2-digit", month: "short", ...(span > 300 * 86400000 ? { year: "2-digit" } : {}) })
        : new Date(v).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" });
  const xTicks = xTime
    ? Array.from({ length: 5 }, (_, i) => x0 + (i / 4) * (x1 - x0))
    : niceTicks(x0, x1, 5).filter((v) => v >= x0 && v <= x1);
  // End labels for 2+ series, pushed apart so they don't overlap.
  const ends = series
    .map((_, s) => {
      const last = [...pts].reverse().find((p) => p.ys[s] != null);
      return { s, y: last ? sy(last.ys[s]!) : -1 };
    })
    .filter((e) => e.y >= 0)
    .sort((a, b) => a.y - b.y);
  for (let i = 1; i < ends.length; i++) if (ends[i].y - ends[i - 1].y < 13) ends[i].y = ends[i - 1].y + 13;
  const h = hover != null ? pts[hover] : null;
  return (
    <div ref={ref} className="relative w-full">
      <Legend names={names} colors={colors} />
      <svg
        width={w}
        height={height}
        className="block text-zinc-500"
        role="img"
        aria-label={`Grafico a linee di ${names.join(", ")} per ${result.columns[x].name}`}
        onPointerMove={(e) => {
          const r = (e.currentTarget as SVGSVGElement).getBoundingClientRect();
          const v = x0 + ((e.clientX - r.left - m.left) / iw) * (x1 - x0);
          let lo = 0;
          let hi = pts.length - 1;
          while (hi - lo > 1) {
            const mid = (lo + hi) >> 1;
            if (pts[mid].x < v) lo = mid;
            else hi = mid;
          }
          setHover(Math.abs(pts[lo].x - v) <= Math.abs(pts[hi].x - v) ? lo : hi);
        }}
        onPointerLeave={() => setHover(null)}
      >
        {yTicks.map((t) => (
          <g key={t}>
            <line x1={m.left} x2={w - m.right} y1={sy(t)} y2={sy(t)} className={t === 0 ? "stroke-zinc-400 dark:stroke-zinc-600" : "stroke-zinc-200 dark:stroke-zinc-800"} strokeWidth={1} />
            <text x={m.left - 6} y={sy(t)} dy="0.32em" textAnchor="end" className="fill-zinc-500 text-[11px] tabular-nums">
              {fmtNum(t)}
            </text>
          </g>
        ))}
        {xTicks.map((t, i) => (
          <text key={i} x={sx(t)} y={height - 8} textAnchor={i === 0 ? "start" : i === xTicks.length - 1 ? "end" : "middle"} className="fill-zinc-500 text-[11px]">
            {fmtX(t)}
          </text>
        ))}
        {series.map((_, s) => {
          let d = "";
          let pen = false;
          for (const p of pts) {
            const v = p.ys[s];
            if (v == null || !Number.isFinite(v)) {
              pen = false;
              continue;
            }
            d += `${pen ? "L" : "M"}${sx(p.x).toFixed(1)},${sy(v).toFixed(1)}`;
            pen = true;
          }
          return <path key={s} d={d} fill="none" stroke={colors[s]} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />;
        })}
        {pts.length <= 40 &&
          series.map((_, s) =>
            pts.map((p, i) => (p.ys[s] == null ? null : <circle key={`${s}-${i}`} cx={sx(p.x)} cy={sy(p.ys[s]!)} r={2.5} fill={colors[s]} />)),
          )}
        {names.length > 1 &&
          ends.map((e) => (
            <text key={e.s} x={w - m.right + 6} y={e.y} dy="0.32em" className="fill-zinc-700 text-[11px] dark:fill-zinc-300">
              {names[e.s].length > 13 ? `${names[e.s].slice(0, 12)}…` : names[e.s]}
            </text>
          ))}
        {h && (
          <g>
            <line x1={sx(h.x)} x2={sx(h.x)} y1={m.top} y2={m.top + ih} className="stroke-zinc-400" strokeWidth={1} />
            {series.map((_, s) =>
              h.ys[s] == null ? null : (
                <circle key={s} cx={sx(h.x)} cy={sy(h.ys[s]!)} r={4.5} fill={colors[s]} className="stroke-white dark:stroke-zinc-950" strokeWidth={2} />
              ),
            )}
          </g>
        )}
      </svg>
      {h && (
        <div
          className="pointer-events-none absolute z-10 rounded-md border border-zinc-200 bg-white px-2 py-1.5 text-xs shadow-md dark:border-zinc-700 dark:bg-zinc-900"
          style={{ left: Math.min(sx(h.x) + 12, w - 200), top: 36 }}
        >
          <div className="mb-0.5 font-medium text-zinc-800 dark:text-zinc-200">{h.label}</div>
          {series.map((_, s) => (
            <div key={s} className="flex items-center gap-1.5 text-zinc-600 dark:text-zinc-400">
              <span className="inline-block h-2 w-2 rounded-sm" style={{ background: colors[s] }} />
              <span className="flex-1">{names[s]}</span>
              <span className="pl-3 font-medium text-zinc-800 tabular-nums dark:text-zinc-200">{h.ys[s] == null ? "—" : fmtFull(h.ys[s]!)}</span>
            </div>
          ))}
        </div>
      )}
      <p className="mt-1 text-[11px] text-zinc-500">
        {pts.length} punti{result.truncated ? " · il risultato è troncato al limite di righe" : ""}
      </p>
    </div>
  );
}

function BarChart({ result, x, series, colors }: { result: ResultSet; x: number; series: number[]; colors: string[] }) {
  const [ref, width] = useWidth<HTMLDivElement>();
  const [hover, setHover] = useState<number | null>(null);
  const rows = result.rows.slice(0, MAX_BARS).map((r) => ({ label: cellText(r[x]) ?? "(null)", ys: series.map((i) => (cellText(r[i]) == null ? null : Number(cellText(r[i])))) }));
  const names = series.map((i) => result.columns[i].name);
  const all = rows.flatMap((r) => r.ys.filter((v): v is number => v != null && Number.isFinite(v)));
  const ticks = niceTicks(Math.min(0, ...all), Math.max(0, ...all));
  const v0 = ticks[0];
  const v1 = ticks[ticks.length - 1];
  const barH = series.length > 1 ? 10 : 16;
  const band = barH * series.length + 2 * (series.length - 1) + 10;
  const labelW = Math.min(180, Math.max(60, ...rows.map((r) => r.label.length * 6.5)));
  const m = { top: 4, right: 56, bottom: 22, left: labelW + 8 };
  const w = Math.max(240, width);
  const iw = w - m.left - m.right;
  const height = m.top + rows.length * band + m.bottom;
  const sx = (v: number) => m.left + ((v - v0) / (v1 - v0)) * iw;
  return (
    <div ref={ref} className="relative w-full">
      <Legend names={names} colors={colors} />
      <svg width={w} height={height} className="block" role="img" aria-label={`Grafico a barre di ${names.join(", ")} per ${result.columns[x].name}`}>
        {ticks.map((t) => (
          <g key={t}>
            <line x1={sx(t)} x2={sx(t)} y1={m.top} y2={height - m.bottom} className={t === 0 ? "stroke-zinc-400 dark:stroke-zinc-600" : "stroke-zinc-200 dark:stroke-zinc-800"} strokeWidth={1} />
            <text x={sx(t)} y={height - 6} textAnchor="middle" className="fill-zinc-500 text-[11px] tabular-nums">
              {fmtNum(t)}
            </text>
          </g>
        ))}
        {rows.map((r, i) => {
          const top = m.top + i * band + 5;
          return (
            <g key={i} onPointerEnter={() => setHover(i)} onPointerLeave={() => setHover(null)}>
              <rect x={0} y={top - 5} width={w} height={band} fill="transparent" className={hover === i ? "fill-zinc-100 dark:fill-zinc-800/60" : ""} />
              <text x={m.left - 8} y={top + (band - 10) / 2} dy="0.32em" textAnchor="end" className="fill-zinc-700 text-[11px] dark:fill-zinc-300">
                {r.label.length > labelW / 6.5 ? `${r.label.slice(0, Math.floor(labelW / 6.5) - 1)}…` : r.label}
              </text>
              {r.ys.map((v, s) => {
                if (v == null || !Number.isFinite(v)) return null;
                const a = sx(Math.min(0, v));
                const b = sx(Math.max(0, v));
                return <rect key={s} x={a} y={top + s * (barH + 2)} width={Math.max(1, b - a)} height={barH} rx={2} fill={colors[s]} />;
              })}
              {series.length === 1 && r.ys[0] != null && (
                <text x={sx(Math.max(0, r.ys[0]))} dx={4} y={top + barH / 2} dy="0.32em" className="fill-zinc-600 text-[11px] tabular-nums dark:fill-zinc-400">
                  {fmtNum(r.ys[0])}
                </text>
              )}
            </g>
          );
        })}
      </svg>
      {hover != null && series.length > 1 && (
        <div
          className="pointer-events-none absolute z-10 rounded-md border border-zinc-200 bg-white px-2 py-1.5 text-xs shadow-md dark:border-zinc-700 dark:bg-zinc-900"
          style={{ left: m.left + 8, top: m.top + hover * band + band + 24 }}
        >
          <div className="mb-0.5 font-medium text-zinc-800 dark:text-zinc-200">{rows[hover].label}</div>
          {series.map((_, s) => (
            <div key={s} className="flex items-center gap-1.5 text-zinc-600 dark:text-zinc-400">
              <span className="inline-block h-2 w-2 rounded-sm" style={{ background: colors[s] }} />
              <span className="flex-1">{names[s]}</span>
              <span className="pl-3 font-medium text-zinc-800 tabular-nums dark:text-zinc-200">{rows[hover].ys[s] == null ? "—" : fmtFull(rows[hover].ys[s]!)}</span>
            </div>
          ))}
        </div>
      )}
      {result.rows.length > MAX_BARS && <p className="mt-1 text-[11px] text-zinc-500">Mostrate le prime {MAX_BARS} righe di {result.rows.length}: ordina o filtra nella query.</p>}
    </div>
  );
}
