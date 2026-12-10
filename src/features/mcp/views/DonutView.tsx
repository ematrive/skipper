/** A doughnut of a dashboard box: total in the middle, legend with values and shares, small slices in «Altro». */
import { useMemo, useState } from "react";
import { formatValue } from "../../../lib/cellFormat";
import { color, Dot } from "./palette";

const MAX_SLICES = 7;

export function DonutView({ items, format }: { items: { label: string; value: number }[]; format?: string }) {
  const [hover, setHover] = useState<number | null>(null);
  const slices = useMemo(() => {
    const sorted = [...items].filter((x) => x.value > 0).sort((a, b) => b.value - a.value);
    if (sorted.length <= MAX_SLICES) return sorted;
    const rest = sorted.slice(MAX_SLICES - 1).reduce((a, x) => a + x.value, 0);
    return [...sorted.slice(0, MAX_SLICES - 1), { label: "Altro", value: rest }];
  }, [items]);
  const total = slices.reduce((a, x) => a + x.value, 0);
  const f = (v: number) => formatValue(v, format);
  if (!total) return <p className="p-3 text-xs text-zinc-500">Niente da mostrare.</p>;
  const R = 50;
  const r = 32;
  let a0 = -Math.PI / 2;
  const arcs = slices.map((x, i) => {
    const a1 = a0 + (x.value / total) * Math.PI * 2;
    const big = a1 - a0 > Math.PI ? 1 : 0;
    const p = (rad: number, ang: number) => `${(60 + rad * Math.cos(ang)).toFixed(2)},${(60 + rad * Math.sin(ang)).toFixed(2)}`;
    // A whole circle cannot be one arc: two halves.
    const d =
      slices.length === 1
        ? `M${p(R, 0)}A${R},${R} 0 1 1 ${p(R, Math.PI)}A${R},${R} 0 1 1 ${p(R, 0)}M${p(r, 0)}A${r},${r} 0 1 0 ${p(r, Math.PI)}A${r},${r} 0 1 0 ${p(r, 0)}Z`
        : `M${p(R, a0)}A${R},${R} 0 ${big} 1 ${p(R, a1)}L${p(r, a1)}A${r},${r} 0 ${big} 0 ${p(r, a0)}Z`;
    a0 = a1;
    return <path key={i} d={d} fill={color(i)} fillRule="evenodd" opacity={hover == null || hover === i ? 1 : 0.45} onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)} />;
  });
  const h = hover != null ? slices[hover] : null;
  return (
    <div className="flex h-full min-h-0 flex-wrap content-center items-center justify-center gap-3 overflow-auto p-3">
      <svg viewBox="0 0 120 120" className="aspect-square w-[min(11rem,45%)] min-w-24 shrink-0">
        {arcs}
        <text x={60} y={58} textAnchor="middle" fontSize={h ? 9 : 14} fontWeight={600} fill="currentColor" className="tabular-nums">
          {h ? (h.label.length > 14 ? `${h.label.slice(0, 13)}…` : h.label) : f(total)}
        </text>
        <text x={60} y={72} textAnchor="middle" fontSize={9} fill="currentColor" opacity={0.6} className="tabular-nums">
          {h ? `${f(h.value)} · ${Math.round((h.value / total) * 100)}%` : "totale"}
        </text>
      </svg>
      <ul className="min-w-36 flex-1 space-y-1 text-xs">
        {slices.map((x, i) => (
          <li key={i} className={`flex items-center gap-1.5 rounded px-1 ${hover === i ? "bg-zinc-100 dark:bg-zinc-800" : ""}`} onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)}>
            <Dot c={color(i)} />
            <span className="min-w-0 flex-1 truncate" title={x.label}>
              {x.label}
            </span>
            <span className="font-medium tabular-nums">{f(x.value)}</span>
            <span className="w-9 text-right text-zinc-500 tabular-nums">{Math.round((x.value / total) * 100)}%</span>
          </li>
        ))}
      </ul>
    </div>
  );
}
