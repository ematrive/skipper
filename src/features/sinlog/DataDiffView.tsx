/**
 * Row-level comparison of one table on two connections (by primary key), with the
 * actions to align them: copy missing / different rows (quick copy), delete extra rows.
 */
import { ArrowLeft, ArrowRight, Diff, Loader2, RefreshCw, Square, Trash2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { serverPrefix, errMsg, sinlogApi, sqlApi, type Cell, type ConnectionConfig, type DataDiff, type DiffRow, type RowEdit } from "../../lib/api";
import { cancelJob } from "../../lib/jobs";
import { confirmDialog } from "../../lib/dialog";
import { prodNote } from "../../lib/prodConfirm";
import { HelpButton } from "../help/HelpButton";
import { OBJECTS_CHANGED, openQuickCopy, useSide } from "../tools/QuickCopy";
import { supports } from "../../lib/capabilities";

export interface DataDiffSpec {
  a: string;
  aSchema: string;
  table: string;
  b?: string;
}

type Filter = "all" | DiffRow["kind"];
const KIND: Record<DiffRow["kind"], { label: string; cls: string }> = {
  onlyA: { label: "solo in A", cls: "bg-sky-100 text-sky-800 dark:bg-sky-950 dark:text-sky-300" },
  onlyB: { label: "solo in B", cls: "bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300" },
  different: { label: "diversa", cls: "bg-violet-100 text-violet-800 dark:bg-violet-950 dark:text-violet-300" },
};
const LIMIT = 1000;

function SideSelect({
  label,
  conns,
  id,
  setId,
  side,
  table,
  setTable,
}: {
  label: string;
  conns: ConnectionConfig[];
  id: string;
  setId: (v: string) => void;
  side: ReturnType<typeof useSide>;
  table: string;
  setTable: (v: string) => void;
}) {
  return (
    <div className="flex items-end gap-2">
      <label>
        <span className="label">{label}</span>
        <select className="field w-56" value={id} onChange={(e) => setId(e.target.value)}>
          <option value="">—</option>
          {conns.map((c) => (
            <option key={c.id} value={c.id}>
              {serverPrefix(c)}
              {c.name}
              {c.production ? " (PROD)" : ""}
            </option>
          ))}
        </select>
      </label>
      <label>
        <span className="label">Schema</span>
        <select className="field w-36 font-mono" value={side.schema} onChange={(e) => side.setSchema(e.target.value)} disabled={!side.schemas.length}>
          {side.schemas.map((s) => (
            <option key={s}>{s}</option>
          ))}
        </select>
      </label>
      <label>
        <span className="label">Tabella</span>
        <select className="field w-48 font-mono" value={table} onChange={(e) => setTable(e.target.value)} disabled={!side.tables.length}>
          <option value="">—</option>
          {side.tables.map((t) => (
            <option key={t.name}>{t.name}</option>
          ))}
        </select>
      </label>
      {side.loading && <Loader2 className="mb-2 size-4 animate-spin" />}
    </div>
  );
}

const show = (v: Cell) => (v === null ? <span className="text-zinc-400 italic">NULL</span> : v.length > 80 ? `${v.slice(0, 80)}…` : v);

/** `initial`: opened as a tab of a connection (prefilled). */
export function DataDiffView({ connections, initial }: { connections: ConnectionConfig[]; initial?: DataDiffSpec }) {
  const conns = useMemo(() => connections.filter((c) => supports(c.kind, "datadiff")), [connections]);
  const [pre] = useState<DataDiffSpec | null>(initial ?? null);
  const [a, setA] = useState(initial?.a ?? "");
  const [b, setB] = useState(initial?.b ?? "");
  const sa = useSide(a, pre?.a === a ? pre.aSchema : undefined);
  const sb = useSide(b, undefined, sa.schema || pre?.aSchema);
  const [ta, setTa] = useState(initial?.table ?? "");
  const [tb, setTb] = useState(initial?.table ?? "");
  const [filter, setFilter] = useState("");
  const [diff, setDiff] = useState<DataDiff | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [running, setRunning] = useState<{ id: string; rows: number; total: number | null; message: string | null } | null>(null);
  const [show_, setShow] = useState<Filter>("all");
  // What the shown result was computed on (actions use this, not the current pickers).
  const [ran, setRan] = useState<{ a: string; b: string; aSchema: string; bSchema: string; aTable: string; bTable: string; filter: string } | null>(null);

  // Same table name on the other side, when it exists.
  useEffect(() => {
    if (ta && !tb && sb.tables.some((t) => t.name === ta)) setTb(ta);
  }, [ta, tb, sb.tables]);
  useEffect(() => {
    if (sa.objects && ta && !sa.tables.some((t) => t.name === ta)) setTa("");
  }, [sa.objects, sa.tables, ta]);
  useEffect(() => {
    if (sb.objects && tb && !sb.tables.some((t) => t.name === tb)) setTb("");
  }, [sb.objects, sb.tables, tb]);

  const run = async (r = { a, b, aSchema: sa.schema, bSchema: sb.schema, aTable: ta, bTable: tb, filter }) => {
    const id = crypto.randomUUID();
    setRunning({ id, rows: 0, total: null, message: null });
    setError(null);
    try {
      const d = await sinlogApi.dataDiff(
        r.a,
        r.b,
        id,
        { aSchema: r.aSchema, aTable: r.aTable, bSchema: r.bSchema, bTable: r.bTable, filter: r.filter.trim() || null, limit: LIMIT },
        (rows, total, message) => setRunning((x) => x && { ...x, rows, total: total ?? x.total, message: message ?? x.message }),
      );
      setDiff(d);
      setRan(r);
      setShow("all");
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setRunning(null);
    }
  };

  // A quick copy from this view finished: compare again.
  useEffect(() => {
    const on = (e: Event) => {
      const d = (e as CustomEvent<{ connId: string; schema: string }>).detail;
      if (ran && !running && ((d.connId === ran.a && d.schema === ran.aSchema) || (d.connId === ran.b && d.schema === ran.bSchema))) run(ran);
    };
    window.addEventListener(OBJECTS_CHANGED, on);
    return () => window.removeEventListener(OBJECTS_CHANGED, on);
  });

  const rows = diff?.rows.filter((r) => show_ === "all" || r.kind === show_) ?? [];
  const keysOf = (kinds: DiffRow["kind"][]) =>
    (diff?.rows ?? []).filter((r) => kinds.includes(r.kind)).map((r) => Object.fromEntries(diff!.keyColumns.map((k, i) => [k, r.key[i]])) as Record<string, Cell>);
  const nameOf = (id: string) => conns.find((c) => c.id === id)?.name ?? id;

  const copy = (dir: "ab" | "ba") => {
    if (!ran) return;
    const [src, dst] = dir === "ab" ? [ran.a, ran.b] : [ran.b, ran.a];
    const [ss, ds] = dir === "ab" ? [ran.aSchema, ran.bSchema] : [ran.bSchema, ran.aSchema];
    const [st, dt] = dir === "ab" ? [ran.aTable, ran.bTable] : [ran.bTable, ran.aTable];
    const keys = keysOf([dir === "ab" ? "onlyA" : "onlyB", "different"]);
    openQuickCopy({ source: { connId: src, schema: ss, table: st, keys }, target: { connId: dst, schema: ds, table: dt }, pick: "target" });
  };

  const remove = async (side: "a" | "b") => {
    if (!ran || !diff) return;
    const [id, schema, table] = side === "a" ? [ran.a, ran.aSchema, ran.aTable] : [ran.b, ran.bSchema, ran.bTable];
    const edits: RowEdit[] = keysOf([side === "a" ? "onlyA" : "onlyB"]).map((key) => ({ op: "delete", key }));
    try {
      const preview = await sqlApi.previewEdits(id, schema, table, edits);
      const c = conns.find((c) => c.id === id);
      const prod = c?.production;
      const ok = await confirmDialog({
        title: `${prod ? "PRODUZIONE — " : ""}Eliminare ${edits.length} righe da ${nameOf(id)}?`,
        body: preview.slice(0, 30).join("\n") + (preview.length > 30 ? `\n… e altre ${preview.length - 30}` : "") + (prod ? `\n\n${prodNote(c!.name)}` : ""),
        confirmLabel: "Elimina",
        danger: true,
      });
      if (!ok) return;
      await sqlApi.applyEdits(id, schema, table, edits);
      await run(ran);
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const nA = diff ? Math.min(diff.onlyA, LIMIT) + Math.min(diff.different, LIMIT) : 0;
  const nB = diff ? Math.min(diff.onlyB, LIMIT) + Math.min(diff.different, LIMIT) : 0;
  const pct = running?.total ? Math.min(100, Math.round((running.rows / running.total) * 100)) : null;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-end gap-x-6 gap-y-3 border-b border-zinc-200 p-3 dark:border-zinc-800">
        <SideSelect label="A (riferimento)" conns={conns} id={a} setId={(v) => (setA(v), setTa(""))} side={sa} table={ta} setTable={setTa} />
        <SideSelect label="B (da confrontare)" conns={conns} id={b} setId={(v) => (setB(v), setTb(""))} side={sb} table={tb} setTable={setTb} />
        <label className="min-w-64 flex-1">
          <span className="label">Filtro su entrambe (WHERE, opzionale)</span>
          <input className="field font-mono" value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="es. created_at >= '2026-11-01'" />
        </label>
        {running ? (
          <button className="btn" onClick={() => cancelJob(running.id)}>
            <Square className="size-4" /> Interrompi
          </button>
        ) : (
          <button className="btn btn-primary" disabled={!a || !b || !sa.schema || !sb.schema || !ta || !tb} onClick={() => run()}>
            <Diff className="size-4" /> Confronta
          </button>
        )}
        <HelpButton topic="multi-cliente#confronto-dati" />
      </div>
      {[sa.error, sb.error, error].filter(Boolean).map((e) => (
        <div key={e} className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">
          {e}
        </div>
      ))}
      {running && (
        <div className="flex items-center gap-3 border-b border-zinc-200 px-3 py-2 text-xs text-zinc-600 dark:border-zinc-800 dark:text-zinc-300">
          <Loader2 className="size-4 animate-spin" />
          <span>{running.message ?? "avvio…"}</span>
          <span className="tabular-nums">
            {running.rows.toLocaleString("it")} righe lette{running.total ? ` su ~${running.total.toLocaleString("it")}` : ""}
          </span>
          {pct !== null && (
            <div className="h-1.5 w-48 overflow-hidden rounded bg-zinc-200 dark:bg-zinc-800">
              <div className="h-full bg-sky-600" style={{ width: `${pct}%` }} />
            </div>
          )}
        </div>
      )}
      {!diff && !running && (
        <div className="flex flex-1 items-center justify-center p-6 text-center text-zinc-500">
          Scegli la stessa tabella su due connessioni: le righe vengono abbinate per chiave primaria.
          <br />
          Puoi partire anche dal tasto destro su una tabella → «Confronta dati con».
        </div>
      )}
      {diff && ran && (
        <>
          <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800">
            {(
              [
                ["all", `Tutte le differenze (${(diff.onlyA + diff.onlyB + diff.different).toLocaleString("it")})`],
                ["different", `Diverse (${diff.different.toLocaleString("it")})`],
                ["onlyA", `Solo in A (${diff.onlyA.toLocaleString("it")})`],
                ["onlyB", `Solo in B (${diff.onlyB.toLocaleString("it")})`],
              ] as [Filter, string][]
            ).map(([f, l]) => (
              <button
                key={f}
                className={`rounded-md px-2.5 py-1 ${show_ === f ? "bg-zinc-200 font-semibold dark:bg-zinc-800" : "text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-900"}`}
                onClick={() => setShow(f)}
              >
                {l}
              </button>
            ))}
            <span className="text-xs text-zinc-500">
              · {diff.identical.toLocaleString("it")} identiche · A {diff.rowsA.toLocaleString("it")} righe, B {diff.rowsB.toLocaleString("it")}
            </span>
            <div className="flex-1" />
            <button className="btn px-2 py-1 text-xs" onClick={() => run(ran)} title="Ricalcola">
              <RefreshCw className="size-3.5" />
            </button>
          </div>
          <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 bg-zinc-50 px-3 py-2 text-xs dark:border-zinc-800 dark:bg-zinc-900/50">
            <span className="text-zinc-500">Allinea:</span>
            <button className="btn px-2 py-1 text-xs" disabled={!nA} onClick={() => copy("ab")} title="Copia in B le righe che mancano o sono diverse (aggiornandole)">
              <ArrowRight className="size-3.5" /> A → B ({nA.toLocaleString("it")} righe)
            </button>
            <button className="btn px-2 py-1 text-xs" disabled={!nB} onClick={() => copy("ba")} title="Copia in A le righe che mancano o sono diverse (aggiornandole)">
              <ArrowLeft className="size-3.5" /> B → A ({nB.toLocaleString("it")} righe)
            </button>
            <button className="btn px-2 py-1 text-xs" disabled={!diff.onlyB} onClick={() => remove("b")}>
              <Trash2 className="size-3.5" /> Elimina da B le {Math.min(diff.onlyB, LIMIT).toLocaleString("it")} righe solo in B
            </button>
            <button className="btn px-2 py-1 text-xs" disabled={!diff.onlyA} onClick={() => remove("a")}>
              <Trash2 className="size-3.5" /> Elimina da A le {Math.min(diff.onlyA, LIMIT).toLocaleString("it")} righe solo in A
            </button>
            {diff.truncated && (
              <span className="text-amber-700 dark:text-amber-400">
                Elencate al massimo {LIMIT.toLocaleString("it")} righe per tipo: dopo l'allineamento il confronto riparte da solo e mostra le successive.
              </span>
            )}
          </div>
          {(diff.onlyAColumns.length > 0 || diff.onlyBColumns.length > 0) && (
            <p className="border-b border-zinc-200 px-3 py-1.5 text-xs text-zinc-500 dark:border-zinc-800">
              Colonne non confrontate:
              {diff.onlyAColumns.length > 0 && <span className="font-mono"> solo in A {diff.onlyAColumns.join(", ")}</span>}
              {diff.onlyBColumns.length > 0 && <span className="font-mono"> · solo in B {diff.onlyBColumns.join(", ")}</span>}
            </p>
          )}
          <div className="min-h-0 flex-1 overflow-auto">
            {rows.length === 0 ? (
              <p className="p-6 text-center text-emerald-600">{show_ === "all" ? "Nessuna differenza: le tabelle coincidono." : "Nessuna riga di questo tipo."}</p>
            ) : (
              <table className="w-full text-left text-xs">
                <thead className="sticky top-0 bg-zinc-100 dark:bg-zinc-900">
                  <tr>
                    <th className="w-24 px-3 py-1">Stato</th>
                    <th className="px-3 py-1 font-mono">{diff.keyColumns.join(", ")}</th>
                    <th className="px-3 py-1">Colonne diverse: valore in A → valore in B</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((r, i) => (
                    <tr key={`${r.kind}-${i}`} className="border-b border-zinc-100 align-top dark:border-zinc-800">
                      <td className="px-3 py-1">
                        <span className={`rounded px-1.5 py-0.5 text-[10px] font-semibold ${KIND[r.kind].cls}`}>{KIND[r.kind].label}</span>
                      </td>
                      <td className="px-3 py-1 font-mono select-text">{r.key.map((k) => k ?? "NULL").join(", ")}</td>
                      <td className="px-3 py-1 font-mono select-text">
                        {r.changed.map((c, j) => (
                          <div key={c}>
                            <span className="text-zinc-500">{c}:</span> <span className="text-sky-700 dark:text-sky-400">{show(r.a[j])}</span> →{" "}
                            <span className="text-amber-700 dark:text-amber-400">{show(r.b[j])}</span>
                          </div>
                        ))}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        </>
      )}
    </div>
  );
}
