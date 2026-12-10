/**
 * Bar and line charts of a dashboard box: values formatted (hours, %, €), a box with every series
 * while hovering, horizontal bars (also on their own when the labels are long) and stacked ones,
 * values on the bars when there is room, a legend that hides a series on click, lines with points,
 * a shaded area and a vertical guide.
 */
import { useEffect, useRef, useState } from "react";
import { formatValue } from "../../../lib/cellFormat";
import { color, Dot, HoverBox } from "./palette";

export interface ChartData {
  render: "bar" | "line";
  labels: string[];
  series: { name: string; values: number[] }[];
  format?: string;
  horizontal?: boolean;
  stacked?: boolean;
}

const niceMax = (v: number) => {
  if (v <= 0) return 1;
  const p = 10 ** Math.floor(Math.log10(v));
  return [1, 2, 2.5, 5, 10].map((m) => m * p).find((m) => m >= v) ?? v;
};

export function ChartView({ s }: { s: ChartData }) {
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 300, h: 160 });
  const [hover, setHover] = useState<{ i: number; x: number; y: number } | null>(null);
  const [off, setOff] = useState<Set<number>>(new Set());
  const legend = s.series.length > 1;
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setSize({ w: Math.max(160, e.contentRect.width), h: Math.max(90, e.contentRect.height) }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const f = (v: number) => formatValue(v, s.format);
  const vis = s.series.map((x, k) => ({ ...x, k })).filter((x) => !off.has(x.k));
  const n = s.labels.length;
  const stacked = s.render === "bar" && !!s.stacked;
  const totals = s.labels.map((_, i) => vis.reduce((a, x) => a + Math.max(0, x.values[i] ?? 0), 0));
  const max = niceMax(stacked ? Math.max(0, ...totals) : Math.max(0, ...vis.flatMap((x) => x.values)));
  const longLabels = Math.max(0, ...s.labels.map((l) => l.length)) > 10;
  const horizontal = s.render === "bar" && (s.horizontal ?? (longLabels && n <= 24));
  const toggle = (k: number) =>
    setOff((o) => {
      const next = new Set(o);
      if (!next.delete(k) && next.size < s.series.length - 1) next.add(k);
      return next;
    });

  const tip = hover && (
    <HoverBox x={hover.x} y={hover.y} w={size.w}>
      <div className="mb-0.5 font-semibold">{s.labels[hover.i]}</div>
      {vis.map((x) => (
        <div key={x.k} className="flex items-center gap-1.5 tabular-nums">
          <Dot c={color(x.k)} />
          <span className="min-w-0 flex-1 truncate">{x.name || "valore"}</span>
          <span className="font-medium">{f(x.values[hover.i] ?? 0)}</span>
        </div>
      ))}
      {stacked && vis.length > 1 && <div className="mt-0.5 border-t border-zinc-200 pt-0.5 text-right font-semibold tabular-nums dark:border-zinc-700">{f(totals[hover.i])}</div>}
    </HoverBox>
  );

  let svg: React.ReactNode;
  if (horizontal) {
    // Labels on the left, bars to the right, value at the end of each bar.
    const lw = Math.min(size.w * 0.4, Math.max(40, Math.max(...s.labels.map((l) => l.length)) * 6.2 + 8));
    const vw = Math.max(36, f(max).length * 6.5 + 6);
    const iw = size.w - lw - vw - 8;
    const rowH = Math.max(14, Math.min(28, (size.h - 4) / Math.max(1, n)));
    const bh = rowH * 0.7;
    // Characters that fit in the labels' column (the whole label in the tooltip).
    const fit = Math.max(3, Math.floor((lw - 8) / 6.2));
    svg = (
      <svg width={size.w} height={Math.max(size.h, rowH * n + 4)} className="text-zinc-500" onMouseLeave={() => setHover(null)}>
        {s.labels.map((l, i) => {
          const y0 = 2 + rowH * i;
          let x0 = lw;
          return (
            <g key={i} onMouseMove={(e) => setHover({ i, x: e.nativeEvent.offsetX, y: y0 })}>
              <rect x={0} y={y0} width={size.w} height={rowH} fill={hover?.i === i ? "currentColor" : "transparent"} opacity={0.08} />
              <text x={lw - 6} y={y0 + rowH / 2 + 3.5} textAnchor="end" fontSize={11} fill="currentColor">
                {l.length > fit ? `${l.slice(0, Math.max(1, fit - 1))}…` : l}
                <title>{l}</title>
              </text>
              {vis.map((x, j) => {
                const v = Math.max(0, x.values[i] ?? 0);
                const w = (v / max) * iw;
                const r = stacked ? <rect key={x.k} x={x0} y={y0 + (rowH - bh) / 2} width={w} height={bh} rx={2} fill={color(x.k)} /> : <rect key={x.k} x={lw} y={y0 + (rowH - bh) / 2 + (bh / vis.length) * j} width={w} height={bh / vis.length} rx={2} fill={color(x.k)} />;
                x0 += w;
                return r;
              })}
              <text x={lw + ((stacked ? totals[i] : Math.max(0, ...vis.map((x) => x.values[i] ?? 0))) / max) * iw + 4} y={y0 + rowH / 2 + 3.5} fontSize={10} fill="currentColor" className="tabular-nums">
                {f(stacked ? totals[i] : Math.max(...vis.map((x) => x.values[i] ?? 0)))}
              </text>
            </g>
          );
        })}
      </svg>
    );
  } else {
    const pad = { l: Math.min(80, Math.max(f(max).length, f(max / 2).length) * 6.5 + 10), r: 10, t: 10, b: 18 };
    const iw = size.w - pad.l - pad.r;
    const ih = size.h - pad.t - pad.b;
    const y = (v: number) => pad.t + ih - (Math.max(0, v) / max) * ih;
    const slot = iw / Math.max(1, n);
    const xMid = (i: number) => pad.l + slot * i + slot / 2;
    const every = Math.ceil(n / Math.max(1, Math.floor(iw / 52)));
    const bw = stacked ? slot * 0.65 : Math.max(2, (slot * 0.7) / Math.max(1, vis.length));
    const showValues = s.render === "bar" && bw >= 22 && n <= 16;
    svg = (
      <svg width={size.w} height={size.h} className="text-zinc-500" onMouseLeave={() => setHover(null)}>
        {[0, 0.25, 0.5, 0.75, 1].map((q) => (
          <g key={q}>
            <line x1={pad.l} x2={size.w - pad.r} y1={y(max * q)} y2={y(max * q)} stroke="currentColor" strokeOpacity={q ? 0.12 : 0.35} />
            {(q * 4) % 2 === 0 && (
              <text x={pad.l - 4} y={y(max * q) + 3} textAnchor="end" fontSize={10} fill="currentColor" className="tabular-nums">
                {f(max * q)}
              </text>
            )}
          </g>
        ))}
        {s.labels.map((l, i) =>
          i % every === 0 ? (
            <text key={i} x={xMid(i)} y={size.h - 4} textAnchor="middle" fontSize={10} fill="currentColor">
              {l.length > 10 ? `${l.slice(0, 9)}…` : l}
            </text>
          ) : null,
        )}
        {hover && <line x1={xMid(hover.i)} x2={xMid(hover.i)} y1={pad.t} y2={pad.t + ih} stroke="currentColor" strokeOpacity={0.35} strokeDasharray="3 3" />}
        {s.render === "bar"
          ? s.labels.map((_, i) => {
              let base = 0;
              return (
                <g key={i} opacity={hover == null || hover.i === i ? 1 : 0.55}>
                  {vis.map((x, j) => {
                    const v = Math.max(0, x.values[i] ?? 0);
                    if (stacked) {
                      const r = <rect key={x.k} x={xMid(i) - bw / 2} y={y(base + v)} width={bw} height={Math.max(0, y(base) - y(base + v))} fill={color(x.k)} />;
                      base += v;
                      return r;
                    }
                    const x0 = xMid(i) - (bw * vis.length) / 2 + bw * j;
                    return (
                      <g key={x.k}>
                        <rect x={x0} y={y(v)} width={bw} height={Math.max(0, pad.t + ih - y(v))} rx={2} fill={color(x.k)} />
                        {showValues && v > 0 && (
                          <text x={x0 + bw / 2} y={y(v) - 3} textAnchor="middle" fontSize={9} fill="currentColor" className="tabular-nums">
                            {f(v)}
                          </text>
                        )}
                      </g>
                    );
                  })}
                  {stacked && showValues && totals[i] > 0 && (
                    <text x={xMid(i)} y={y(totals[i]) - 3} textAnchor="middle" fontSize={9} fill="currentColor" className="tabular-nums">
                      {f(totals[i])}
                    </text>
                  )}
                </g>
              );
            })
          : vis.map((x) => {
              const d = x.values.map((v, i) => `${i ? "L" : "M"}${xMid(i).toFixed(1)},${y(v).toFixed(1)}`).join("");
              return (
                <g key={x.k}>
                  {vis.length === 1 && n > 1 && <path d={`${d}L${xMid(n - 1)},${pad.t + ih}L${xMid(0)},${pad.t + ih}Z`} fill={color(x.k)} opacity={0.12} />}
                  <path d={d} fill="none" stroke={color(x.k)} strokeWidth={2} strokeLinejoin="round" />
                  {(n <= 40 || hover) &&
                    x.values.map((v, i) => (n <= 40 || hover?.i === i ? <circle key={i} cx={xMid(i)} cy={y(v)} r={hover?.i === i ? 4 : 2.5} fill={color(x.k)} stroke="white" strokeWidth={1} /> : null))}
                </g>
              );
            })}
        {s.labels.map((_, i) => (
          <rect key={`h${i}`} x={pad.l + slot * i} y={pad.t} width={slot} height={ih} fill="transparent" onMouseMove={(e) => setHover({ i, x: e.nativeEvent.offsetX, y: e.nativeEvent.offsetY })} />
        ))}
      </svg>
    );
  }

  return (
    <div className="flex h-full min-h-0 flex-col p-2">
      <div ref={box} className={`relative min-h-0 flex-1 ${horizontal ? "overflow-y-auto" : "overflow-hidden"}`}>
        {svg}
        {tip}
      </div>
      {legend && (
        <div className="flex flex-wrap gap-x-3 pt-1 text-[11px] text-zinc-600 dark:text-zinc-300">
          {s.series.map((x, k) => (
            <button key={k} className={`flex items-center gap-1 ${off.has(k) ? "opacity-40 line-through" : ""}`} onClick={() => toggle(k)} title={off.has(k) ? "Mostra" : "Nascondi"}>
              <Dot c={color(k)} />
              {x.name || `serie ${k + 1}`}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
