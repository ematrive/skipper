/** Progress bars of a dashboard box: value over max with its share, red past 100%. */
import { formatValue } from "../../../lib/cellFormat";
import { TONE_COLOR } from "./palette";

export function ProgressView({ items }: { items: { label: string; value: number; max: number; format?: string; tone?: string }[] }) {
  if (!items.length) return <p className="p-3 text-xs text-zinc-500">Niente da mostrare.</p>;
  return (
    <ul className="h-full space-y-2.5 overflow-auto p-3 text-xs">
      {items.map((x, i) => {
        const share = x.max > 0 ? x.value / x.max : 0;
        const over = share > 1;
        const c = over ? TONE_COLOR.red : x.tone && TONE_COLOR[x.tone] ? TONE_COLOR[x.tone] : share >= 0.999 ? TONE_COLOR.green : TONE_COLOR.blue;
        return (
          <li key={i}>
            <div className="mb-0.5 flex items-baseline gap-2">
              <span className="min-w-0 flex-1 truncate font-medium" title={x.label}>
                {x.label}
              </span>
              <span className="text-zinc-500 tabular-nums">
                {formatValue(x.value, x.format)} / {formatValue(x.max, x.format)}
              </span>
              <span className={`w-10 text-right font-semibold tabular-nums ${over ? "text-red-600" : ""}`}>{x.max > 0 ? `${Math.round(share * 100)}%` : "—"}</span>
            </div>
            <div className="h-2 overflow-hidden rounded-full bg-zinc-200 dark:bg-zinc-700">
              <div className="h-full rounded-full transition-[width]" style={{ width: `${Math.min(1, share) * 100}%`, background: c }} />
            </div>
          </li>
        );
      })}
    </ul>
  );
}
