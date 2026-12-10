import { AlertTriangle, ChevronDown, ChevronRight, CircleCheck } from "lucide-react";
import { useState } from "react";
import { allWarnings, maxRows, type Plan, type PlanNode } from "./explain";

const fmt = (n: number) => n.toLocaleString("it", { maximumFractionDigits: n < 10 ? 2 : 0 });

function Node({ node, depth, max }: { node: PlanNode; depth: number; max: number }) {
  const [open, setOpen] = useState(true);
  const rows = node.actualRows ?? node.rows;
  return (
    <li>
      <div
        className={`flex items-start gap-2 rounded px-1 py-1 hover:bg-zinc-100 dark:hover:bg-zinc-900 ${node.warnings.length ? "bg-amber-50/60 dark:bg-amber-950/20" : ""}`}
        style={{ paddingLeft: depth * 18 + 4 }}
      >
        <button className={`mt-0.5 text-zinc-400 ${node.children.length ? "" : "invisible"}`} onClick={() => setOpen(!open)} aria-label={open ? "Chiudi" : "Apri"}>
          {open ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />}
        </button>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-baseline gap-x-2">
            <span className="font-medium text-zinc-800 dark:text-zinc-200">{node.op}</span>
            {node.table && <span className="font-mono text-sky-700 dark:text-sky-400">{node.table}</span>}
            {node.index && <span className="text-xs text-zinc-500">indice {node.index}</span>}
          </div>
          {node.details.map((d, i) => (
            <div key={i} className="truncate font-mono text-[11px] text-zinc-500" title={d}>
              {d}
            </div>
          ))}
          {node.warnings.map((w, i) => (
            <div key={i} className="flex items-center gap-1 text-xs text-amber-700 dark:text-amber-400">
              <AlertTriangle className="size-3.5 shrink-0" /> {w}
            </div>
          ))}
        </div>
        <div className="w-60 shrink-0 text-right text-xs whitespace-nowrap text-zinc-600 tabular-nums dark:text-zinc-400">
          {rows != null && (
            <>
              <div className="flex items-center justify-end gap-2">
                <div className="h-1.5 w-20 overflow-hidden rounded bg-zinc-200 dark:bg-zinc-800" title="Righe rispetto al passo più grande">
                  <div className="h-full rounded bg-zinc-500 dark:bg-zinc-400" style={{ width: `${max ? Math.max(2, (rows / max) * 100) : 0}%` }} />
                </div>
                <span>
                  {fmt(rows)} {node.actualRows != null ? "righe" : "righe stim."}
                </span>
              </div>
              {node.actualRows != null && node.rows != null && <div className="text-[11px] text-zinc-500">stimate {fmt(node.rows)}</div>}
            </>
          )}
          {node.timeMs != null && <div>{fmt(node.timeMs)} ms</div>}
          {node.cost != null && <div className="text-[11px] text-zinc-500">costo {fmt(node.cost)}</div>}
        </div>
      </div>
      {open && node.children.length > 0 && (
        <ul>
          {node.children.map((c, i) => (
            <Node key={i} node={c} depth={depth + 1} max={max} />
          ))}
        </ul>
      )}
    </li>
  );
}

/** Execution plan as a tree: estimated (or actual) rows, cost, warnings on full scans, filesorts, temporary tables… */
export function PlanView({ plan, analyze }: { plan: Plan; analyze: boolean }) {
  const [raw, setRaw] = useState(false);
  const warnings = allWarnings(plan.root);
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-3 border-b border-zinc-200 px-2 py-1 text-xs dark:border-zinc-800">
        {plan.text ? (
          <span className="text-zinc-500">EXPLAIN ANALYZE: la query è stata eseguita, tempi reali per ogni passo</span>
        ) : warnings.length ? (
          <span className="flex items-center gap-1 text-amber-700 dark:text-amber-400">
            <AlertTriangle className="size-3.5" /> {warnings.length} {warnings.length === 1 ? "punto da guardare" : "punti da guardare"}
          </span>
        ) : (
          <span className="flex items-center gap-1 text-emerald-700 dark:text-emerald-400">
            <CircleCheck className="size-3.5" /> nessuna scansione completa o ordinamento costoso evidente
          </span>
        )}
        {!plan.text && <span className="text-zinc-500">{analyze ? "valori reali (ANALYZE: la query è stata eseguita)" : "stime dell'ottimizzatore, la query non è stata eseguita"}</span>}
        <div className="flex-1" />
        {!plan.text && (
          <label className="flex items-center gap-1 text-zinc-500">
            <input type="checkbox" checked={raw} onChange={(e) => setRaw(e.target.checked)} /> originale
          </label>
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-auto p-2 text-sm">
        {plan.text || raw ? (
          <pre className="font-mono text-xs whitespace-pre-wrap text-zinc-700 select-text dark:text-zinc-300">{plan.text ?? prettyJson(plan.raw)}</pre>
        ) : (
          <ul>
            <Node node={plan.root} depth={0} max={maxRows(plan.root)} />
          </ul>
        )}
      </div>
    </div>
  );
}

function prettyJson(s: string): string {
  try {
    return JSON.stringify(JSON.parse(s), null, 2);
  } catch {
    return s;
  }
}
