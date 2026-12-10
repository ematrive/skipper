import { Plus, X } from "lucide-react";
import { OPS, type Cond, type FilterState } from "../../lib/sqlbuild";

interface Props {
  columns: { name: string; type: string }[];
  value: FilterState;
  onChange: (f: FilterState) => void;
  onApply: (f: FilterState) => void;
  dirty: boolean;
}

/** Multi-field filter editor: conditions joined by AND/OR plus free SQL. */
export function FilterBar({ columns, value, onChange, onApply, dirty }: Props) {
  const set = (i: number, patch: Partial<Cond>) => onChange({ ...value, conds: value.conds.map((c, j) => (j === i ? { ...c, ...patch } : c)) });
  const remove = (i: number) => {
    const next = { ...value, conds: value.conds.filter((_, j) => j !== i) };
    onChange(next);
    onApply(next);
  };
  const add = () => onChange({ ...value, conds: [...value.conds, { col: columns[0]?.name ?? "", op: "eq", value: "" }] });
  const enter = (e: React.KeyboardEvent) => {
    if (e.key === "Enter") onApply(value);
  };
  return (
    <div className="flex flex-col gap-1 border-b border-zinc-200 bg-zinc-50 px-2 py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-900/50">
      {value.conds.map((c, i) => {
        const nvals = OPS.find((o) => o.op === c.op)?.values ?? 1;
        const type = columns.find((x) => x.name === c.col)?.type ?? "";
        return (
          <div key={i} className="flex items-center gap-1.5">
            <span className="w-10 text-right font-mono text-zinc-500">
              {i === 0 ? (
                "WHERE"
              ) : (
                <button className="rounded px-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Cambia AND/OR" onClick={() => onChange({ ...value, join: value.join === "AND" ? "OR" : "AND" })}>
                  {value.join}
                </button>
              )}
            </span>
            <input type="checkbox" checked={!c.off} onChange={(e) => set(i, { off: !e.target.checked })} title="Attiva/disattiva" />
            <select className="field w-48 py-0.5 font-mono text-xs" value={c.col} onChange={(e) => set(i, { col: e.target.value })}>
              {columns.map((col) => (
                <option key={col.name} value={col.name}>
                  {col.name}
                </option>
              ))}
            </select>
            <select className="field w-32 py-0.5 text-xs" value={c.op} onChange={(e) => set(i, { op: e.target.value as Cond["op"] })}>
              {OPS.map((o) => (
                <option key={o.op} value={o.op}>
                  {o.label}
                </option>
              ))}
            </select>
            {nvals >= 1 && (
              <input
                className="field w-56 py-0.5 font-mono text-xs"
                value={c.value}
                placeholder={c.op === "in" ? "a, b, c" : type}
                onChange={(e) => set(i, { value: e.target.value })}
                onKeyDown={enter}
              />
            )}
            {nvals === 2 && (
              <>
                <span className="text-zinc-500">e</span>
                <input className="field w-40 py-0.5 font-mono text-xs" value={c.value2 ?? ""} onChange={(e) => set(i, { value2: e.target.value })} onKeyDown={enter} />
              </>
            )}
            <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => remove(i)} title="Rimuovi condizione">
              <X className="size-3.5" />
            </button>
          </div>
        );
      })}
      <div className="flex items-center gap-1.5">
        <button className="btn px-2 py-0.5 text-xs" onClick={add}>
          <Plus className="size-3" /> Condizione
        </button>
        <span className="ml-2 font-mono text-zinc-500">{value.conds.length ? "AND" : "WHERE"}</span>
        <input
          className="field max-w-xl min-w-56 flex-1 py-0.5 font-mono text-xs"
          placeholder="SQL libero, es. status = 'error' AND id > 100"
          value={value.raw}
          onChange={(e) => onChange({ ...value, raw: e.target.value })}
          onKeyDown={enter}
        />
        <button className={`btn px-2 py-0.5 text-xs ${dirty ? "btn-primary" : ""}`} onClick={() => onApply(value)}>
          Applica
        </button>
        {(value.conds.length > 0 || value.raw) && (
          <button
            className="btn px-2 py-0.5 text-xs"
            onClick={() => {
              const empty = { conds: [], join: value.join, raw: "" };
              onChange(empty);
              onApply(empty);
            }}
          >
            Rimuovi filtri
          </button>
        )}
      </div>
    </div>
  );
}
