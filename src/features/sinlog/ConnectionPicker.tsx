import { useMemo, useState } from "react";
import { connLabel, matchConn, type ConnectionConfig } from "../../lib/api";

/** Checkbox list of connections grouped by customer. */
export function ConnectionPicker({ connections, value, onChange }: { connections: ConnectionConfig[]; value: Set<string>; onChange: (v: Set<string>) => void }) {
  const [q, setQ] = useState("");
  const groups = useMemo(() => {
    const m = new Map<string, ConnectionConfig[]>();
    for (const c of connections) {
      if (!matchConn(c, q)) continue;
      const g = c.group || "Senza workspace";
      m.set(g, [...(m.get(g) ?? []), c]);
    }
    return [...m.entries()];
  }, [connections, q]);
  const toggle = (ids: string[], on: boolean) => {
    const n = new Set(value);
    for (const id of ids) {
      if (on) n.add(id);
      else n.delete(id);
    }
    onChange(n);
  };
  const shown = groups.flatMap(([, cs]) => cs.map((c) => c.id));
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex gap-1 p-2">
        <input className="field py-1" placeholder="filtra (nome, cliente, tag)" value={q} onChange={(e) => setQ(e.target.value)} />
        <button className="btn shrink-0 px-2 py-1 text-xs" onClick={() => toggle(shown, true)}>
          tutte
        </button>
        <button className="btn shrink-0 px-2 py-1 text-xs" onClick={() => toggle(shown, false)}>
          nessuna
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto px-2 pb-2">
        {groups.map(([g, cs]) => (
          <div key={g} className="mb-2">
            <label className="flex items-center gap-1.5 text-[11px] font-semibold tracking-wide text-zinc-500 uppercase">
              <input type="checkbox" checked={cs.every((c) => value.has(c.id))} onChange={(e) => toggle(cs.map((c) => c.id), e.target.checked)} /> {g}
            </label>
            {cs.map((c) => (
              <label key={c.id} className="flex items-center gap-1.5 py-0.5 pl-4">
                <input type="checkbox" checked={value.has(c.id)} onChange={(e) => toggle([c.id], e.target.checked)} />
                <span className="truncate">{connLabel(c)}</span>
                {c.production && <span className="rounded bg-red-600 px-1 text-[10px] font-bold text-white">PROD</span>}
                <span className="text-[10px] text-zinc-500">{c.kind}</span>
              </label>
            ))}
          </div>
        ))}
      </div>
      <div className="border-t border-zinc-200 px-2 py-1 text-xs text-zinc-500 dark:border-zinc-800">{value.size} selezionate</div>
    </div>
  );
}
