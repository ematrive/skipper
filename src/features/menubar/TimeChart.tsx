import { useMemo, useState } from "react";
import { useTheme } from "../../lib/theme";
import { SERIES, niceTicks, useWidth } from "../sql/ResultChart";

/**
 * A small chart of the last minutes for a menu bar widget's panel: one or two series on one axis.
 * `stack`: the second series sits on the first (CPU user + system). `mirror`: the second goes
 * under the zero line, same scale (in / out, read / write). Gaps (screen locked, widget off) break
 * the line. Hover: a crosshair and the values at that time.
 */
export interface Series {
  label: string;
  /** Values in time order, null where there is none. */
  values: (number | null)[];
}

const H = 92;
const PAD_L = 34;
const PAD_T = 6;
const PAD_B = 4;
/** More than this between two points: no line across. */
const GAP_MS = 12_000;

interface Bucket {
  t: number;
  v: (number | null)[];
}

/** Averages the points in buckets of equal time, about one per 2 px. */
function buckets(times: number[], series: Series[], from: number, to: number, n: number): Bucket[] {
  const out: Bucket[] = [];
  const step = (to - from) / n;
  let i = 0;
  while (i < times.length && times[i] < from) i++;
  let lastT = -Infinity;
  for (let b = 0; b < n; b++) {
    const end = from + (b + 1) * step;
    const sum = series.map(() => 0);
    const cnt = series.map(() => 0);
    let t = -1;
    let first = -1;
    while (i < times.length && times[i] < end) {
      if (first < 0) first = times[i];
      series.forEach((s, k) => {
        const v = s.values[i];
        if (v != null) {
          sum[k] += v;
          cnt[k]++;
        }
      });
      t = times[i];
      i++;
    }
    if (t < 0) continue;
    // A gap between the samples themselves, not between buckets (an hour: about 24 s each).
    if (first - lastT > GAP_MS && out.length) out.push({ t: lastT + 1, v: series.map(() => null) });
    out.push({ t, v: sum.map((s, k) => (cnt[k] ? s / cnt[k] : null)) });
    lastT = t;
  }
  return out;
}

export function TimeChart({ times, series, range, max, fmt, tip = fmt, stack, mirror, now, height = H }: { times: number[]; series: Series[]; range: number; max?: number; fmt: (v: number) => string; tip?: (v: number) => string; stack?: boolean; mirror?: boolean; now: number; height?: number }) {
  const [ref, width] = useWidth<HTMLDivElement>();
  const { resolved } = useTheme();
  const colors = SERIES[resolved];
  const [hover, setHover] = useState<number | null>(null);
  const from = now - range;
  const plotW = Math.max(10, width - PAD_L);
  const data = useMemo(() => buckets(times, series, from, now, Math.max(10, Math.floor(plotW / 2))), [times, series, from, now, plotW]);
  const top = (b: Bucket) => (stack ? (b.v[0] ?? 0) + (b.v[1] ?? 0) : (b.v[0] ?? 0));
  const peakUp = Math.max(0, ...data.map(top));
  const peakDown = mirror ? Math.max(0, ...data.map((b) => b.v[1] ?? 0)) : 0;
  const peak = Math.max(peakUp, peakDown);
  const ticks = max != null ? [0, max / 2, max] : niceTicks(0, Math.max(peak, 1), 2);
  const yMax = ticks[ticks.length - 1];
  const plotH = height - PAD_T - PAD_B;
  const zeroY = mirror ? PAD_T + plotH / 2 : PAD_T + plotH;
  const half = mirror ? plotH / 2 : plotH;
  const x = (t: number) => PAD_L + ((t - from) / range) * plotW;
  const yUp = (v: number) => zeroY - (Math.min(v, yMax) / yMax) * half;
  const yDown = (v: number) => zeroY + (Math.min(v, yMax) / yMax) * half;

  /** Closed areas, one per run without gaps. */
  const area = (val: (b: Bucket) => number | null, base: (b: Bucket) => number, y: (v: number) => number) => {
    const runs: Bucket[][] = [];
    let cur: Bucket[] = [];
    for (const b of data) {
      if (val(b) == null) {
        if (cur.length) runs.push(cur);
        cur = [];
      } else cur.push(b);
    }
    if (cur.length) runs.push(cur);
    return runs.map((r) => {
      const upper = r.map((b) => `${x(b.t).toFixed(1)},${y(val(b)!).toFixed(1)}`);
      const lower = [...r].reverse().map((b) => `${x(b.t).toFixed(1)},${y(base(b)).toFixed(1)}`);
      return { fill: `M${upper.join("L")}L${lower.join("L")}Z`, line: `M${upper.join("L")}` };
    });
  };
  const s0 = area((b) => b.v[0], () => 0, yUp);
  const s1 = series.length < 2 ? [] : stack ? area((b) => (b.v[1] == null ? null : (b.v[0] ?? 0) + b.v[1]), (b) => b.v[0] ?? 0, yUp) : area((b) => b.v[1], () => 0, mirror ? yDown : yUp);

  const hb = hover != null ? data[hover] : null;
  const onMove = (e: React.MouseEvent<SVGSVGElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const t = from + ((e.clientX - r.left - PAD_L) / plotW) * range;
    let best = -1;
    let dist = Infinity;
    data.forEach((b, i) => {
      if (b.v.every((v) => v == null)) return;
      const d = Math.abs(b.t - t);
      if (d < dist) {
        dist = d;
        best = i;
      }
    });
    setHover(best >= 0 && dist < range / 20 ? best : null);
  };
  const time = (t: number) => new Date(t).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  const axis = resolved === "dark" ? "#3f3f46" : "#e4e4e7";

  return (
    <div ref={ref} className="relative">
      <svg width={width} height={height} onMouseMove={onMove} onMouseLeave={() => setHover(null)} className="block">
        {(mirror ? [yMax, 0, yMax] : ticks).map((v, i) => {
          const y = mirror ? [PAD_T, zeroY, PAD_T + plotH][i] : yUp(v);
          return (
            <g key={i}>
              <line x1={PAD_L} x2={PAD_L + plotW} y1={y} y2={y} stroke={axis} strokeWidth={1} />
              <text x={PAD_L - 4} y={y + 3} textAnchor="end" className="fill-zinc-500 text-[9px] tabular-nums">
                {v === 0 ? "0" : fmt(v)}
              </text>
            </g>
          );
        })}
        {s0.map((p, i) => (
          <g key={`a${i}`}>
            <path d={p.fill} fill={colors[0]} fillOpacity={0.18} />
            <path d={p.line} fill="none" stroke={colors[0]} strokeWidth={1.5} strokeLinejoin="round" />
          </g>
        ))}
        {s1.map((p, i) => (
          <g key={`b${i}`}>
            <path d={p.fill} fill={colors[1]} fillOpacity={0.18} />
            <path d={p.line} fill="none" stroke={colors[1]} strokeWidth={1.5} strokeLinejoin="round" />
          </g>
        ))}
        {hb && <line x1={x(hb.t)} x2={x(hb.t)} y1={PAD_T} y2={PAD_T + plotH} stroke={resolved === "dark" ? "#a1a1aa" : "#71717a"} strokeWidth={1} />}
      </svg>
      {hb && (
        <div className="pointer-events-none absolute top-0 z-10 rounded border border-zinc-200 bg-white px-1.5 py-1 text-[10px] leading-tight shadow-sm dark:border-zinc-700 dark:bg-zinc-800" style={x(hb.t) > width / 2 ? { right: width - x(hb.t) + 6 } : { left: x(hb.t) + 6 }}>
          <div className="text-zinc-500 tabular-nums">{time(hb.t)}</div>
          {series.map((s, i) =>
            hb.v[i] == null ? null : (
              <div key={s.label} className="flex items-center gap-1 whitespace-nowrap tabular-nums">
                <span className="inline-block size-2 rounded-sm" style={{ background: colors[i] }} />
                {s.label} <span className="font-medium">{tip(hb.v[i]!)}</span>
              </div>
            ),
          )}
        </div>
      )}
      {series.length > 1 && (
        <div className="mt-1 flex gap-3 pl-[34px] text-[10px] text-zinc-500">
          {series.map((s, i) => (
            <span key={s.label} className="flex items-center gap-1">
              <span className="inline-block size-2 rounded-sm" style={{ background: colors[i] }} />
              {s.label}
              {mirror && <span className="text-zinc-400">{i === 0 ? "(sopra)" : "(sotto)"}</span>}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}
