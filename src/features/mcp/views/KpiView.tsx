/** Key numbers of a dashboard box: value with its format, change ▲/▼, bar to a target, small trend. */
import { formatValue } from "../../../lib/cellFormat";
import type { Kpi } from "../../../lib/recipe";
import { TONE_COLOR, TONE_TEXT } from "./palette";

function Spark({ values, c }: { values: number[]; c: string }) {
  if (values.length < 2) return null;
  const w = 90;
  const h = 22;
  const min = Math.min(...values);
  const max = Math.max(...values);
  const y = (v: number) => h - 2 - ((v - min) / (max - min || 1)) * (h - 4);
  const d = values.map((v, i) => `${i ? "L" : "M"}${((i / (values.length - 1)) * w).toFixed(1)},${y(v).toFixed(1)}`).join("");
  return (
    <svg width={w} height={h} className="mx-auto mt-1 block">
      <path d={`${d}L${w},${h}L0,${h}Z`} fill={c} opacity={0.12} />
      <path d={d} fill="none" stroke={c} strokeWidth={1.5} />
    </svg>
  );
}

function One({ k }: { k: Kpi }) {
  const value = k.num != null && k.format ? formatValue(k.num, k.format) : k.num != null ? formatValue(k.num) : k.value;
  const good = k.delta == null ? null : (k.delta >= 0) === (k.deltaGood !== "down");
  const accent = k.tone && TONE_COLOR[k.tone] ? TONE_COLOR[k.tone] : "#0284c7";
  const pct = k.target && k.num != null ? Math.max(0, Math.min(1, k.num / k.target)) : null;
  return (
    <div className="min-w-28 flex-1 px-2 text-center" title={k.hint}>
      <div className={`text-2xl leading-tight font-semibold tabular-nums ${k.tone ? (TONE_TEXT[k.tone] ?? "") : ""}`}>{value}</div>
      <div className="truncate text-[11px] text-zinc-500">{k.label}</div>
      {k.delta != null && (
        <div className={`text-[11px] font-medium tabular-nums ${k.delta === 0 ? "text-zinc-500" : good ? "text-emerald-600" : "text-red-600"}`}>
          {k.delta > 0 ? "▲" : k.delta < 0 ? "▼" : "="} {formatValue(Math.abs(k.delta), "percent")}
        </div>
      )}
      {pct != null && (
        <div className="mx-auto mt-1 max-w-32" title={`${value} su ${formatValue(k.target!, k.format)}`}>
          <div className="h-1.5 overflow-hidden rounded-full bg-zinc-200 dark:bg-zinc-700">
            <div className="h-full rounded-full" style={{ width: `${pct * 100}%`, background: k.num! > k.target! ? TONE_COLOR.red : accent }} />
          </div>
          <div className="mt-0.5 text-[10px] text-zinc-400">su {formatValue(k.target!, k.format)}</div>
        </div>
      )}
      {k.trend && <Spark values={k.trend} c={accent} />}
      {k.hint && !k.trend && pct == null && <div className="text-[10px] text-zinc-400">{k.hint}</div>}
    </div>
  );
}

export function KpiView({ items }: { items: Kpi[] }) {
  return (
    <div className="flex h-full flex-wrap content-center items-start justify-around gap-y-4 overflow-auto p-3">
      {items.map((k, i) => (
        <One key={i} k={k} />
      ))}
    </div>
  );
}
