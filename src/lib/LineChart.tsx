import { useEffect, useRef, useState } from "react";

export function niceMax(v: number): number {
  if (v <= 0) return 1;
  const p = 10 ** Math.floor(Math.log10(v));
  for (const m of [1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10]) if (m * p >= v) return m * p;
  return 10 * p;
}

export const hhmmss = (t: number) => new Date(t).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit", second: "2-digit" });

export interface ChartPoint {
  t: number;
  v: number | null;
}

/** Line chart with one axis, recessive grid, crosshair + tooltip; an optional second series (e.g. network out)
 * shares the axis and gets a legend. */
export function LineChart({
  title,
  points,
  format,
  fixedMax,
  reference,
  label,
  second,
}: {
  title: string;
  points: ChartPoint[];
  format: (v: number) => string;
  fixedMax?: number;
  reference?: { value: number; label: string };
  /** Legend of the first series (only with `second`). */
  label?: string;
  second?: { label: string; points: ChartPoint[] };
}) {
  const box = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(400);
  const [hover, setHover] = useState<number | null>(null);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setW(Math.max(200, e.contentRect.width)));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const H = 120;
  const vals = [...points, ...(second?.points ?? [])].map((p) => p.v).filter((v): v is number => v != null);
  const refInRange = reference && reference.value <= Math.max(...vals, 0) * 2;
  const max = fixedMax ?? niceMax(Math.max(...vals, refInRange ? reference!.value : 0, 0));
  // Room for the longest axis label («190.6 KB/s» needs more than «100%»).
  const pad = { l: Math.max(40, Math.min(96, Math.max(format(max).length, format(max / 2).length) * 6.2 + 12)), r: 8, t: 8, b: 18 };
  const iw = w - pad.l - pad.r;
  const ih = H - pad.t - pad.b;
  const n = points.length;
  const x = (i: number) => pad.l + (n <= 1 ? iw : (i / (n - 1)) * iw);
  const y = (v: number) => pad.t + ih - (v / max) * ih;
  // Gaps (null) break the line instead of dropping to zero.
  const line = (ps: ChartPoint[]) => ps.reduce((d, p, i) => (p.v == null ? d : d + `${d && ps[i - 1]?.v != null ? "L" : "M"}${x(i).toFixed(1)},${y(p.v).toFixed(1)}`), "");
  const path = line(points);
  const path2 = second ? line(second.points) : "";
  const last = [...points].reverse().find((p) => p.v != null);
  const last2 = second && [...second.points].reverse().find((p) => p.v != null);
  const hp = hover != null ? points[hover] : null;
  const hp2 = hover != null ? second?.points[hover] : null;

  return (
    <div className="rounded-lg border border-zinc-200 bg-white p-3 dark:border-zinc-800 dark:bg-zinc-900">
      <div className="mb-1 flex items-baseline gap-2">
        <span className="text-xs text-zinc-500">{title}</span>
        {second ? (
          <span className="ml-auto flex items-baseline gap-3 font-mono text-sm font-semibold">
            <span className="flex items-center gap-1">
              <span className="inline-block size-2 rounded-full bg-[#2a78d6] dark:bg-[#3987e5]" />
              <span className="font-sans text-[11px] font-normal text-zinc-500">{label}</span> {last?.v != null ? format(last.v) : "—"}
            </span>
            <span className="flex items-center gap-1">
              <span className="inline-block size-2 rounded-full bg-[#d97706]" />
              <span className="font-sans text-[11px] font-normal text-zinc-500">{second.label}</span> {last2?.v != null ? format(last2.v) : "—"}
            </span>
          </span>
        ) : (
          <span className="ml-auto font-mono text-lg font-semibold">{last?.v != null ? format(last.v) : "—"}</span>
        )}
      </div>
      <div ref={box} className="relative">
        <svg
          width={w}
          height={H}
          className="block"
          onPointerMove={(e) => {
            if (n < 2) return;
            const r = (e.currentTarget as SVGSVGElement).getBoundingClientRect();
            const i = Math.round(((e.clientX - r.left - pad.l) / iw) * (n - 1));
            setHover(Math.max(0, Math.min(n - 1, i)));
          }}
          onPointerLeave={() => setHover(null)}
        >
          {[0, 0.5, 1].map((f) => (
            <g key={f}>
              <line x1={pad.l} x2={w - pad.r} y1={y(max * f)} y2={y(max * f)} className="stroke-zinc-200 dark:stroke-zinc-800" strokeWidth={1} />
              <text x={pad.l - 6} y={y(max * f) + 3} textAnchor="end" className="fill-zinc-500 text-[10px]">
                {format(max * f)}
              </text>
            </g>
          ))}
          {refInRange && (
            <g>
              <line x1={pad.l} x2={w - pad.r} y1={y(reference!.value)} y2={y(reference!.value)} className="stroke-zinc-500" strokeWidth={1} strokeDasharray="4 3" />
              <text x={w - pad.r} y={y(reference!.value) - 3} textAnchor="end" className="fill-zinc-500 text-[10px]">
                {reference!.label}
              </text>
            </g>
          )}
          <path d={path} fill="none" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" className="stroke-[#2a78d6] dark:stroke-[#3987e5]" />
          {path2 && <path d={path2} fill="none" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" className="stroke-[#d97706]" />}
          {n > 0 && (
            <>
              <text x={pad.l} y={H - 4} className="fill-zinc-500 text-[10px]">
                {hhmmss(points[0].t)}
              </text>
              <text x={w - pad.r} y={H - 4} textAnchor="end" className="fill-zinc-500 text-[10px]">
                {hhmmss(points[n - 1].t)}
              </text>
            </>
          )}
          {hp && hover != null && (
            <g>
              <line x1={x(hover)} x2={x(hover)} y1={pad.t} y2={pad.t + ih} className="stroke-zinc-400" strokeWidth={1} />
              {hp.v != null && <circle cx={x(hover)} cy={y(hp.v)} r={4} strokeWidth={2} className="fill-[#2a78d6] stroke-white dark:fill-[#3987e5] dark:stroke-zinc-900" />}
            </g>
          )}
        </svg>
        {hp && hover != null && (
          <div
            className="pointer-events-none absolute top-0 rounded border border-zinc-200 bg-white px-2 py-1 text-xs shadow dark:border-zinc-700 dark:bg-zinc-800"
            style={{ left: Math.min(x(hover) + 8, w - 120) }}
          >
            <div className="font-mono font-semibold">
              {second ? `${label} ` : ""}
              {hp.v != null ? format(hp.v) : "—"}
            </div>
            {second && <div className="font-mono font-semibold text-[#d97706]">{`${second.label} ${hp2?.v != null ? format(hp2.v) : "—"}`}</div>}
            <div className="text-zinc-500">{hhmmss(hp.t)}</div>
          </div>
        )}
      </div>
    </div>
  );
}
