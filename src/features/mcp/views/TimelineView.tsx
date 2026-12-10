/** A day's timeline of a dashboard box: an hours axis, one row per group, coloured blocks with times and length. */
import { useEffect, useMemo, useRef, useState } from "react";
import { formatValue } from "../../../lib/cellFormat";
import { color, HoverBox } from "./palette";

type Item = { label: string; start: number; end: number; group: string };
const hm = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;

export function TimelineView({ items }: { items: Item[] }) {
  const box = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(300);
  const [hover, setHover] = useState<{ it: Item; x: number; y: number } | null>(null);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setW(Math.max(200, e.contentRect.width)));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const groups = useMemo(() => [...new Set(items.map((x) => x.group))], [items]);
  if (!items.length) return <p className="p-3 text-xs text-zinc-500">Niente da mostrare.</p>;
  const from = Math.floor(Math.min(...items.map((x) => x.start)) / 60) * 60;
  const to = Math.ceil(Math.max(...items.map((x) => x.end)) / 60) * 60;
  const lw = Math.min(w * 0.3, Math.max(50, Math.max(...groups.map((g) => g.length)) * 6.2 + 10));
  const iw = w - lw - 8;
  const x = (m: number) => lw + ((m - from) / Math.max(60, to - from)) * iw;
  const rowH = 22;
  const hours = Array.from({ length: (to - from) / 60 + 1 }, (_, i) => from + i * 60);
  const every = Math.ceil(hours.length / Math.max(1, Math.floor(iw / 40)));
  const h = 18 + groups.length * rowH;
  return (
    <div ref={box} className="relative h-full overflow-auto p-2" onMouseLeave={() => setHover(null)}>
      <svg width={w} height={h} className="text-zinc-500">
        {hours.map((m, i) => (
          <g key={m}>
            <line x1={x(m)} x2={x(m)} y1={14} y2={h} stroke="currentColor" strokeOpacity={0.15} />
            {i % every === 0 && (
              <text x={x(m)} y={10} textAnchor="middle" fontSize={10} fill="currentColor" className="tabular-nums">
                {hm(m)}
              </text>
            )}
          </g>
        ))}
        {groups.map((g, gi) => (
          <g key={g}>
            <text x={lw - 6} y={18 + gi * rowH + rowH / 2 + 3.5} textAnchor="end" fontSize={11} fill="currentColor">
              {g.length > 24 ? `${g.slice(0, 23)}…` : g}
            </text>
            {items
              .filter((it) => it.group === g)
              .map((it, k) => (
                <rect
                  key={k}
                  x={x(it.start)}
                  y={18 + gi * rowH + 3}
                  width={Math.max(2, x(it.end) - x(it.start))}
                  height={rowH - 6}
                  rx={3}
                  fill={color(gi)}
                  opacity={hover && hover.it !== it ? 0.5 : 1}
                  onMouseMove={(e) => setHover({ it, x: e.nativeEvent.offsetX, y: e.nativeEvent.offsetY })}
                />
              ))}
          </g>
        ))}
      </svg>
      {hover && (
        <HoverBox x={hover.x} y={hover.y} w={w}>
          <div className="font-semibold">{hover.it.label}</div>
          <div className="tabular-nums">
            {hm(hover.it.start)}–{hm(hover.it.end)} · {formatValue(hover.it.end - hover.it.start, "minutes")}
          </div>
        </HoverBox>
      )}
    </div>
  );
}
