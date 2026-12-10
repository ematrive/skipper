import { useState } from "react";

/**
 * Single-series sparkline: 2px line in neutral ink (status colours stay reserved for status), optional dashed
 * threshold, hover tooltip with value and time. The label beside it names the series, so no legend.
 */
export function Sparkline({
  points,
  label,
  format,
  max,
  threshold,
  height = 26,
}: {
  /** [unix seconds, value] oldest first; null values are gaps. */
  points: [number, number | null][];
  label: string;
  format: (v: number) => string;
  /** Fixed top of the scale (e.g. 100 for percentages); default: data max. */
  max?: number;
  threshold?: number;
  height?: number;
}) {
  // Drawn in a 100-unit-wide viewBox stretched to the available width; strokes stay 2px (non-scaling).
  const width = 100;
  const [hover, setHover] = useState<number | null>(null);
  const vals = points.filter((p): p is [number, number] => p[1] != null);
  if (vals.length < 2) return null;
  const t0 = points[0][0];
  const t1 = points[points.length - 1][0];
  const top = Math.max(max ?? 0, ...vals.map((p) => p[1]), threshold ?? 0) || 1;
  const pad = 2;
  const x = (t: number) => ((t - t0) / Math.max(1, t1 - t0)) * width;
  const y = (v: number) => pad + (1 - v / top) * (height - 2 * pad);
  let d = "";
  let pen = false;
  for (const [t, v] of points) {
    if (v == null) {
      pen = false;
      continue;
    }
    d += `${pen ? "L" : "M"}${x(t).toFixed(1)},${y(v).toFixed(1)}`;
    pen = true;
  }
  const last = vals[vals.length - 1];
  const h = hover != null ? vals[hover] : null;
  const when = (t: number) => new Date(t * 1000).toLocaleString("it", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });
  return (
    <div className="flex items-center gap-2 text-[11px]">
      <span className="w-20 shrink-0 truncate text-zinc-500">{label}</span>
      <div className="relative min-w-0 flex-1">
        <svg
          width="100%"
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          preserveAspectRatio="none"
          className="block overflow-visible text-zinc-700 dark:text-zinc-300"
          role="img"
          aria-label={`${label}: ultimo valore ${format(last[1])}`}
          onPointerMove={(e) => {
            const r = (e.currentTarget as SVGSVGElement).getBoundingClientRect();
            const t = t0 + ((e.clientX - r.left) / r.width) * (t1 - t0);
            let best = 0;
            for (let i = 1; i < vals.length; i++) if (Math.abs(vals[i][0] - t) < Math.abs(vals[best][0] - t)) best = i;
            setHover(best);
          }}
          onPointerLeave={() => setHover(null)}
        >
          <line x1={0} x2={width} y1={height - pad} y2={height - pad} className="stroke-zinc-200 dark:stroke-zinc-800" strokeWidth={1} vectorEffect="non-scaling-stroke" />
          {threshold != null && (
            <line x1={0} x2={width} y1={y(threshold)} y2={y(threshold)} className="stroke-zinc-400 dark:stroke-zinc-600" strokeWidth={1} strokeDasharray="2 2" vectorEffect="non-scaling-stroke" />
          )}
          <path d={d} fill="none" stroke="currentColor" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" vectorEffect="non-scaling-stroke" />
          {h && <line x1={x(h[0])} x2={x(h[0])} y1={0} y2={height} className="stroke-zinc-400" strokeWidth={1} vectorEffect="non-scaling-stroke" />}
        </svg>
        {h && (
          <span
            className="pointer-events-none absolute size-2 -translate-x-1/2 -translate-y-1/2 rounded-full bg-zinc-700 ring-2 ring-white dark:bg-zinc-300 dark:ring-zinc-900"
            style={{ left: `${x(h[0])}%`, top: y(h[1]) }}
          />
        )}
        {h && (
          <div style={{ left: `${Math.min(85, Math.max(15, x(h[0])))}%` }} className="pointer-events-none absolute bottom-full z-10 mb-1 -translate-x-1/2 rounded bg-zinc-900 px-1.5 py-0.5 whitespace-nowrap text-white shadow dark:bg-zinc-100 dark:text-zinc-900">
            {format(h[1])} · {when(h[0])}
          </div>
        )}
      </div>
      <span className="w-12 shrink-0 text-right text-zinc-700 tabular-nums dark:text-zinc-300">{format(last[1])}</span>
    </div>
  );
}
