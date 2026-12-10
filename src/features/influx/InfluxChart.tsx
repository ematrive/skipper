import { useMemo, useState } from "react";
import type { InfluxResult } from "../../lib/api";
import { useTheme } from "../../lib/theme";
import { fmtFull, fmtNum, niceTicks, useWidth } from "../sql/ResultChart";

/**
 * Chart of a Flux result: one line per Flux table (series), one panel per field so that a
 * panel never mixes scales (no dual axis). Up to 8 lines per panel in the validated
 * categorical order of the dataviz palette; a line keeps its colour while others are
 * switched on and off. Drag across the plot to zoom on that interval.
 */
const PALETTE = {
  light: ["#2a78d6", "#eb6834", "#1baf7a", "#eda100", "#e87ba4", "#008300", "#6250d6", "#e34948"],
  dark: ["#3987e5", "#d95926", "#199e70", "#c98500", "#d55181", "#008300", "#9085e9", "#e66767"],
};
const MAX_LINES = PALETTE.light.length;

interface Line {
  label: string;
  tags: [string, string][];
  /** [ms, value] sorted by time. */
  pts: [number, number][];
}

interface Panel {
  title: string;
  /** Tags with the same value on every line (shown once, next to the title). */
  common: string;
  lines: Line[];
}

/** Panels from the numeric series (grouped by measurement + field), and the non-numeric ones left out. */
function panels(r: InfluxResult): { panels: Panel[]; skipped: string[]; noTime: boolean } {
  const ti = r.columns.findIndex((c) => c.name === "_time");
  if (ti < 0) return { panels: [], skipped: [], noTime: true };
  const byTitle = new Map<string, Panel>();
  const skipped: string[] = [];
  const multiMeasurement = new Set(r.series.map((s) => s.key.find(([k]) => k === "_measurement")?.[1])).size > 1;
  for (const s of r.series) {
    const field = s.key.find(([k]) => k === "_field")?.[1] ?? "_value";
    const meas = s.key.find(([k]) => k === "_measurement")?.[1];
    const title = multiMeasurement && meas ? `${meas} · ${field}` : field;
    const tags = s.key.filter(([k]) => k !== "_field" && k !== "_measurement");
    if (!s.numeric || s.valueCol == null) {
      skipped.push(`${title}${tags.length ? ` (${tags.map(([k, v]) => `${k}=${v}`).join(" · ")})` : ""}`);
      continue;
    }
    const pts: [number, number][] = [];
    for (let i = s.start; i < s.end; i++) {
      const row = r.rows[i];
      const t = row[ti] ? Date.parse(row[ti]!) : NaN;
      const v = row[s.valueCol] != null ? Number(row[s.valueCol]) : NaN;
      if (Number.isFinite(t) && Number.isFinite(v)) pts.push([t, v]);
    }
    if (!pts.length) continue;
    pts.sort((a, b) => a[0] - b[0]);
    let p = byTitle.get(title);
    if (!p) byTitle.set(title, (p = { title, common: "", lines: [] }));
    p.lines.push({ label: "", tags, pts });
  }
  const out = [...byTitle.values()];
  for (const p of out) {
    // Label = the tags that tell the lines apart; the others go next to the title.
    const keys = [...new Set(p.lines.flatMap((l) => l.tags.map(([k]) => k)))];
    const value = (l: Line, k: string) => l.tags.find(([x]) => x === k)?.[1] ?? "";
    const varying = p.lines.length > 1 ? keys.filter((k) => new Set(p.lines.map((l) => value(l, k))).size > 1) : [];
    p.common = keys.filter((k) => !varying.includes(k)).map((k) => `${k}=${value(p.lines[0], k)}`).join(" · ");
    const seen = new Map<string, number>();
    for (const l of p.lines) {
      const base = varying.map((k) => `${k}=${value(l, k)}`).join(" · ") || p.title;
      // Same label twice (e.g. a projection without tags): append a counter.
      const n = (seen.get(base) ?? 0) + 1;
      seen.set(base, n);
      l.label = n > 1 ? `${base} #${n}` : base;
    }
    p.lines.sort((a, b) => a.label.localeCompare(b.label, "it", { numeric: true }));
  }
  return { panels: out, skipped, noTime: false };
}

/** `fillHeight`: height available (full screen); the panels share it instead of 240 px each. */
export function InfluxChart({ result, onZoom, fillHeight }: { result: InfluxResult; onZoom?: (fromMs: number, toMs: number) => void; fillHeight?: number }) {
  const data = useMemo(() => panels(result), [result]);
  // Shared time domain so the panels line up, and a shared crosshair.
  const [t0, t1] = useMemo(() => {
    let lo = Infinity;
    let hi = -Infinity;
    for (const p of data.panels) for (const l of p.lines) for (const [t] of l.pts) (t < lo && (lo = t), t > hi && (hi = t));
    return lo === Infinity ? [0, 1] : [lo, hi === lo ? lo + 1 : hi];
  }, [data]);
  const [hoverT, setHoverT] = useState<number | null>(null);
  // Each panel also has its title and legend rows (~52 px) and the 16 px gap; 24 px of padding, a line for the skipped series.
  const n = data.panels.length;
  const plotH = fillHeight && n ? Math.max(200, Math.floor((fillHeight - 24 - (data.skipped.length ? 24 : 0) - n * 68 + 16) / n)) : 240;
  if (data.noTime) return <p className="p-3 text-sm text-zinc-500">Il risultato non ha la colonna _time: guardalo nella tabella.</p>;
  return (
    <div className="flex flex-col gap-4 p-3">
      {!data.panels.length && <p className="text-sm text-zinc-500">Nessun valore numerico da disegnare.</p>}
      {data.panels.map((p) => (
        <ChartPanel key={`${p.title}\u0000${p.lines.map((l) => l.label).join("\u0000")}`} panel={p} height={plotH} t0={t0} t1={t1} hoverT={hoverT} setHoverT={setHoverT} onZoom={onZoom} />
      ))}
      {data.skipped.length > 0 && (
        <p className="text-xs text-zinc-500" title={data.skipped.join("\n")}>
          Non disegnate (valori non numerici, vedi tabella): {data.skipped.slice(0, 6).join(", ")}
          {data.skipped.length > 6 ? ` e altre ${data.skipped.length - 6}` : ""}
        </p>
      )}
    </div>
  );
}

function ChartPanel({ panel, height, t0, t1, hoverT, setHoverT, onZoom }: { panel: Panel; height: number; t0: number; t1: number; hoverT: number | null; setHoverT: (t: number | null) => void; onZoom?: (a: number, b: number) => void }) {
  const { resolved } = useTheme();
  const colors = PALETTE[resolved];
  const [ref, width] = useWidth<HTMLDivElement>();
  // Colour slot per line, kept while other lines are toggled (colour follows the line).
  const [slots, setSlots] = useState<Map<string, number>>(() => new Map(panel.lines.slice(0, MAX_LINES).map((l, i) => [l.label, i])));
  const [drag, setDrag] = useState<{ a: number; b: number } | null>(null);
  const shown = panel.lines.filter((l) => slots.has(l.label));
  const toggle = (label: string) =>
    setSlots((cur) => {
      const n = new Map(cur);
      if (n.has(label)) n.delete(label);
      else {
        const used = new Set(n.values());
        const free = Array.from({ length: MAX_LINES }, (_, i) => i).find((i) => !used.has(i));
        if (free === undefined) return cur;
        n.set(label, free);
      }
      return n;
    });

  const m = { top: 8, right: 16, bottom: 26, left: 56 };
  const w = Math.max(240, width);
  const iw = w - m.left - m.right;
  const ih = height - m.top - m.bottom;
  let lo = Infinity;
  let hi = -Infinity;
  for (const l of shown) for (const [, v] of l.pts) (v < lo && (lo = v), v > hi && (hi = v));
  if (lo === Infinity) [lo, hi] = [0, 1];
  // Zero in view when close (magnitudes), otherwise fit the data (e.g. temperatures around 60).
  if (lo > 0 && lo < (hi - lo) * 0.5) lo = 0;
  if (hi < 0 && -hi < (hi - lo) * 0.5) hi = 0;
  const yTicks = niceTicks(lo, hi);
  const y0 = yTicks[0];
  const y1 = yTicks[yTicks.length - 1] === y0 ? y0 + 1 : yTicks[yTicks.length - 1];
  const sx = (t: number) => m.left + ((t - t0) / (t1 - t0)) * iw;
  const sy = (v: number) => m.top + (1 - (v - y0) / (y1 - y0)) * ih;
  const tAt = (clientX: number, svg: Element) => {
    const r = svg.getBoundingClientRect();
    return t0 + Math.max(0, Math.min(1, (clientX - r.left - m.left) / iw)) * (t1 - t0);
  };
  const span = t1 - t0;
  const fmtX = (t: number) =>
    span > 2 * 86400000
      ? new Date(t).toLocaleDateString("it", { day: "2-digit", month: "short", ...(span > 300 * 86400000 ? { year: "2-digit" } : {}) }) +
        (span < 8 * 86400000 ? ` ${new Date(t).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" })}` : "")
      : new Date(t).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit", ...(span < 600000 ? { second: "2-digit" } : {}) });
  const nTicks = Math.max(2, Math.min(6, Math.floor(iw / 120)));
  const xTicks = Array.from({ length: nTicks }, (_, i) => t0 + (i / (nTicks - 1)) * span);

  // Values under the crosshair: nearest point of each line (within a few pixels' worth of time).
  const near = (l: Line, t: number) => {
    let a = 0;
    let b = l.pts.length - 1;
    while (b - a > 1) {
      const mid = (a + b) >> 1;
      if (l.pts[mid][0] < t) a = mid;
      else b = mid;
    }
    const p = Math.abs(l.pts[a][0] - t) <= Math.abs(l.pts[b][0] - t) ? l.pts[a] : l.pts[b];
    return Math.abs(sx(p[0]) - sx(t)) <= 24 ? p : null;
  };
  const hov = hoverT == null ? [] : shown.map((l) => ({ l, p: near(l, hoverT) })).filter((x) => x.p);
  const hx = hoverT == null ? null : sx(hoverT);

  return (
    <section ref={ref} className="relative w-full">
      <h3 className="mb-1 text-sm font-semibold text-zinc-800 dark:text-zinc-200">
        {panel.title}
        {panel.common && <span className="ml-2 text-xs font-normal text-zinc-500">{panel.common}</span>}
      </h3>
      {panel.lines.length > 1 && (
        <div className="mb-1 flex flex-wrap gap-x-3 gap-y-1 text-xs">
          {panel.lines.map((l) => {
            const slot = slots.get(l.label);
            const on = slot !== undefined;
            const full = !on && slots.size >= MAX_LINES;
            return (
              <button
                key={l.label}
                className={`flex items-center gap-1.5 rounded px-1 ${on ? "text-zinc-700 dark:text-zinc-300" : "text-zinc-400 dark:text-zinc-600"} ${full ? "cursor-not-allowed" : "hover:bg-zinc-100 dark:hover:bg-zinc-900"}`}
                onClick={() => toggle(l.label)}
                title={full ? `Al massimo ${MAX_LINES} linee insieme: spegnine una` : on ? "Nascondi" : "Mostra"}
              >
                <span className="inline-block h-2 w-3 rounded-sm" style={on ? { background: colors[slot] } : { border: "1px solid currentColor" }} />
                {l.label}
              </button>
            );
          })}
          {panel.lines.length > MAX_LINES && <span className="text-zinc-500">· {MAX_LINES} su {panel.lines.length} visibili</span>}
        </div>
      )}
      <svg
        width={w}
        height={height}
        className="block touch-none select-none"
        role="img"
        aria-label={`Grafico a linee di ${panel.title}`}
        onPointerMove={(e) => {
          const t = tAt(e.clientX, e.currentTarget);
          setHoverT(t);
          if (drag) setDrag({ ...drag, b: t });
        }}
        onPointerLeave={() => setHoverT(null)}
        onPointerDown={(e) => {
          if (!onZoom || e.button !== 0) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          const t = tAt(e.clientX, e.currentTarget);
          setDrag({ a: t, b: t });
        }}
        onPointerUp={() => {
          if (drag && onZoom && Math.abs(sx(drag.b) - sx(drag.a)) > 6) onZoom(Math.min(drag.a, drag.b), Math.max(drag.a, drag.b));
          setDrag(null);
        }}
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
        {shown.map((l) => {
          let d = "";
          for (let i = 0; i < l.pts.length; i++) d += `${i ? "L" : "M"}${sx(l.pts[i][0]).toFixed(1)},${sy(l.pts[i][1]).toFixed(1)}`;
          return <path key={l.label} d={d} fill="none" stroke={colors[slots.get(l.label)!]} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />;
        })}
        {shown.map((l) => (l.pts.length <= 40 ? l.pts.map(([t, v], i) => <circle key={`${l.label}-${i}`} cx={sx(t)} cy={sy(v)} r={2.5} fill={colors[slots.get(l.label)!]} />) : null))}
        {drag && <rect x={Math.min(sx(drag.a), sx(drag.b))} y={m.top} width={Math.abs(sx(drag.b) - sx(drag.a))} height={ih} className="fill-sky-500/15 stroke-sky-500" strokeWidth={1} />}
        {hx != null && hx >= m.left && hx <= w - m.right && (
          <g>
            <line x1={hx} x2={hx} y1={m.top} y2={m.top + ih} className="stroke-zinc-400" strokeWidth={1} />
            {hov.map(({ l, p }) => (
              <circle key={l.label} cx={sx(p![0])} cy={sy(p![1])} r={4.5} fill={colors[slots.get(l.label)!]} className="stroke-white dark:stroke-zinc-950" strokeWidth={2} />
            ))}
          </g>
        )}
      </svg>
      {hx != null && hov.length > 0 && !drag && (
        <div
          className="pointer-events-none absolute z-10 max-w-80 rounded-md border border-zinc-200 bg-white px-2 py-1.5 text-xs shadow-md dark:border-zinc-700 dark:bg-zinc-900"
          style={{ left: hx > w / 2 ? undefined : hx + 12, right: hx > w / 2 ? w - hx + 12 : undefined, top: 40 }}
        >
          <div className="mb-0.5 font-medium text-zinc-800 dark:text-zinc-200">{new Date(hov[0].p![0]).toLocaleString("it")}</div>
          {hov.map(({ l, p }) => (
            <div key={l.label} className="flex items-center gap-1.5 text-zinc-600 dark:text-zinc-400">
              <span className="inline-block h-2 w-2 shrink-0 rounded-sm" style={{ background: colors[slots.get(l.label)!] }} />
              <span className="flex-1 truncate">{l.label}</span>
              <span className="pl-3 font-medium text-zinc-800 tabular-nums dark:text-zinc-200">{fmtFull(p![1])}</span>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
