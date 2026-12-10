import { KeyRound, Pencil, Plus, Trash2, Undo2, X } from "lucide-react";
import { useMemo, useState } from "react";
import { errMsg, toolsApi, type AlterOp, type ColumnDef, type ColumnInfo, type ConnectionConfig, type DefaultValue, type TableInfo } from "../../lib/api";
import { confirmDialog, formDialog, type FormField } from "../../lib/dialog";
import { confirmTyped } from "../../lib/prodConfirm";
import { ResultGrid } from "./ResultGrid";

const TYPE_HINTS: Record<string, string> = {
  mysql: "es. int, bigint unsigned, varchar(255), text, decimal(10,2), datetime, json, tinyint(1)",
  postgres: "es. integer, bigint, varchar(255), text, numeric(10,2), timestamp, jsonb, boolean",
  sqlite: "es. INTEGER, TEXT, REAL, BLOB",
};

/** Current column → definition used as "old" and as the editor's starting point. */
export function toDef(kind: string, c: ColumnInfo): ColumnDef {
  let def: DefaultValue = { type: "none" };
  if (c.default != null) {
    const d = c.default;
    if (/^null$/i.test(d)) def = { type: "null" };
    else if (kind === "mysql" && !/^(current_timestamp|now\(|uuid\()/i.test(d) && !d.includes("(")) def = { type: "literal", value: d };
    else def = { type: "expression", value: d };
  }
  return { name: c.name, dataType: c.dataType, nullable: c.nullable, default: def, autoIncrement: c.autoIncrement, comment: c.comment || null };
}

async function columnDialog(kind: string, title: string, start: ColumnDef, positions?: string[]): Promise<{ def: ColumnDef; after: string | null } | null> {
  const fields: FormField[] = [
    { name: "name", label: "Nome", value: start.name },
    { name: "type", label: `Tipo (${TYPE_HINTS[kind] ?? ""})`, value: start.dataType },
    { name: "nullable", label: "Valori NULL", value: start.nullable ? "yes" : "no", options: [{ value: "yes", label: "ammessi (NULL)" }, { value: "no", label: "non ammessi (NOT NULL)" }] },
    {
      name: "dkind",
      label: "Default",
      value: start.default.type,
      options: [
        { value: "none", label: "nessuno" },
        { value: "null", label: "NULL" },
        { value: "literal", label: "valore (testo/numero)" },
        { value: "expression", label: "espressione SQL (es. CURRENT_TIMESTAMP)" },
      ],
    },
    { name: "dvalue", label: "Valore default (se valore o espressione)", value: "value" in start.default ? start.default.value : "" },
    { name: "ai", label: "Auto incremento", value: start.autoIncrement ? "yes" : "no", options: [{ value: "no", label: "no" }, { value: "yes", label: "sì" }] },
  ];
  if (kind !== "sqlite") fields.push({ name: "comment", label: "Commento", value: start.comment ?? "" });
  if (positions && kind === "mysql")
    fields.push({ name: "after", label: "Posizione", value: "__end", options: [{ value: "__end", label: "in fondo" }, { value: "", label: "all'inizio" }, ...positions.map((p) => ({ value: p, label: `dopo ${p}` }))] });
  const f = await formDialog({ title, fields, confirmLabel: "OK" });
  if (!f || !f.name.trim() || !f.type.trim()) return null;
  const dk = f.dkind as DefaultValue["type"];
  const dflt: DefaultValue = dk === "literal" || dk === "expression" ? { type: dk, value: f.dvalue } : { type: dk };
  return {
    def: { name: f.name.trim(), dataType: f.type.trim(), nullable: f.nullable === "yes", default: dflt, autoIncrement: f.ai === "yes", comment: f.comment?.trim() || null },
    after: f.after === undefined || f.after === "__end" ? null : f.after,
  };
}

function describeOp(o: AlterOp): string {
  switch (o.op) {
    case "addColumn":
      return `+ colonna ${o.def.name} ${o.def.dataType}`;
    case "modifyColumn":
      return `~ colonna ${o.name}${o.def.name !== o.name ? ` → ${o.def.name}` : ""} ${o.def.dataType}`;
    case "dropColumn":
      return `− colonna ${o.name}`;
    case "addIndex":
      return `+ indice ${o.unique ? "UNIQUE " : ""}${o.name} (${o.columns.join(", ")})`;
    case "dropIndex":
      return `− indice ${o.name}`;
  }
}

/** Structure tab: view + edit columns and indexes, applied as previewed ALTER statements. */
export function StructureEditor({ conn, schema, table, info, editable, onApplied }: { conn: ConnectionConfig; schema: string; table: string; info: TableInfo; editable: boolean; onApplied: () => void }) {
  const [ops, setOps] = useState<AlterOp[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const kind = conn.kind;

  const rows = useMemo(() => {
    const out = info.columns.map((c) => {
      const mod = ops.find((o) => o.op === "modifyColumn" && o.name === c.name) as Extract<AlterOp, { op: "modifyColumn" }> | undefined;
      const dropped = ops.some((o) => o.op === "dropColumn" && o.name === c.name);
      return { info: c, def: mod?.def ?? toDef(kind, c), status: dropped ? "dropped" : mod ? "modified" : "" };
    });
    for (const o of ops) if (o.op === "addColumn") out.push({ info: null as unknown as ColumnInfo, def: o.def, status: "new" });
    return out;
  }, [info, ops, kind]);

  const indexNames = info.indexes.rows.map((r) => r[0] ?? "").filter(Boolean);

  const edit = async (c: ColumnInfo) => {
    const current = (ops.find((o) => o.op === "modifyColumn" && o.name === c.name) as Extract<AlterOp, { op: "modifyColumn" }> | undefined)?.def ?? toDef(kind, c);
    const r = await columnDialog(kind, `Modifica colonna ${c.name}`, current);
    if (!r) return;
    setOps((os) => [...os.filter((o) => !(o.op === "modifyColumn" && o.name === c.name)), { op: "modifyColumn", name: c.name, old: toDef(kind, c), def: r.def }]);
  };
  const add = async () => {
    const r = await columnDialog(kind, "Nuova colonna", { name: "", dataType: "", nullable: true, default: { type: "none" }, autoIncrement: false, comment: null }, info.columns.map((c) => c.name));
    if (r) setOps((os) => [...os, { op: "addColumn", def: r.def, after: r.after }]);
  };
  const toggleDrop = (name: string) =>
    setOps((os) => (os.some((o) => o.op === "dropColumn" && o.name === name) ? os.filter((o) => !(o.op === "dropColumn" && o.name === name)) : [...os.filter((o) => !(o.op === "modifyColumn" && o.name === name)), { op: "dropColumn", name }]));
  const addIndex = async () => {
    const f = await formDialog({
      title: "Nuovo indice",
      fields: [
        { name: "columns", label: `Colonne, separate da virgola (${info.columns.map((c) => c.name).slice(0, 8).join(", ")}…)` },
        { name: "unique", label: "Tipo", options: [{ value: "no", label: "normale" }, { value: "yes", label: "UNIQUE" }] },
        { name: "name", label: "Nome (vuoto = automatico)" },
      ],
    });
    if (!f) return;
    const columns = f.columns.split(",").map((s) => s.trim()).filter(Boolean);
    const unknown = columns.filter((c) => !info.columns.some((x) => x.name === c) && !ops.some((o) => o.op === "addColumn" && o.def.name === c));
    if (!columns.length || unknown.length) return setError(unknown.length ? `Colonne inesistenti: ${unknown.join(", ")}` : "Indica almeno una colonna");
    const name = f.name.trim() || `${table}_${columns.join("_")}_${f.unique === "yes" ? "unique" : "index"}`.slice(0, 60);
    setOps((os) => [...os, { op: "addIndex", name, columns, unique: f.unique === "yes" }]);
  };

  const apply = async () => {
    setError(null);
    try {
      const sql = await toolsApi.previewAlter(conn.id, schema, table, ops);
      const notes =
        kind === "mysql"
          ? "\n\nSu MySQL l'ALTER viene applicato subito (commit implicito) e su tabelle grandi può bloccarle o riscriverle per un po'. MODIFY ridefinisce la colonna: verifica che il tipo sia completo."
          : kind === "postgres"
            ? "\n\nSu Postgres le istruzioni girano in un'unica transazione: o passano tutte o nessuna."
            : "";
      const body = sql.map((s) => s + ";").join("\n\n") + notes;
      const ok = conn.production
        ? await confirmTyped({ action: `Modificare la struttura di ${table}`, target: conn.name, detail: body, name: table, what: "il nome della tabella", button: "Applica in produzione" })
        : await confirmDialog({ title: `Modificare la struttura di ${table}?`, body, confirmLabel: "Applica", danger: true });
      if (!ok) return;
      setBusy(true);
      await toolsApi.applyAlter(conn.id, schema, table, ops);
      setOps([]);
      onApplied();
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  const dflt = (d: DefaultValue) => (d.type === "none" ? "" : d.type === "null" ? "NULL" : d.value);

  return (
    <div className="min-h-0 flex-1 overflow-auto p-3">
      {editable && (
        <div className="mb-2 flex flex-wrap items-center gap-2">
          <button className="btn px-2 py-1 text-xs" onClick={add}>
            <Plus className="size-3.5" /> Colonna
          </button>
          <button className="btn px-2 py-1 text-xs" onClick={addIndex}>
            <Plus className="size-3.5" /> Indice
          </button>
          {ops.length > 0 && (
            <>
              <button className="btn px-2 py-1 text-xs" onClick={() => setOps([])}>
                <Undo2 className="size-3.5" /> Annulla modifiche
              </button>
              <button className="btn btn-primary px-2 py-1 text-xs" onClick={apply} disabled={busy}>
                Anteprima e applica ({ops.length})
              </button>
            </>
          )}
        </div>
      )}
      {error && <div className="mb-2 rounded bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      {ops.length > 0 && (
        <div className="mb-3 flex flex-wrap gap-1">
          {ops.map((o, i) => (
            <span key={i} className="flex items-center gap-1 rounded bg-amber-100 px-2 py-0.5 font-mono text-xs text-amber-900 dark:bg-amber-900/40 dark:text-amber-200">
              {describeOp(o)}
              <button onClick={() => setOps(ops.filter((_, j) => j !== i))} title="Rimuovi">
                <X className="size-3" />
              </button>
            </span>
          ))}
        </div>
      )}
      <h3 className="mb-1 font-semibold">Colonne</h3>
      <table className="mb-4 w-full text-left text-xs">
        <thead className="bg-zinc-100 dark:bg-zinc-900">
          <tr>
            {["#", "colonna", "tipo", "null", "default", "extra", "commento", ""].map((h) => (
              <th key={h} className="px-2 py-1 font-semibold">
                {h}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr
              key={i}
              className={`group border-b border-zinc-100 dark:border-zinc-800 ${r.status === "new" ? "bg-emerald-50 dark:bg-emerald-950/40" : r.status === "modified" ? "bg-amber-50 dark:bg-amber-950/30" : r.status === "dropped" ? "bg-red-50 text-red-700 line-through dark:bg-red-950/40" : ""}`}
            >
              <td className="px-2 py-1 text-zinc-400">{i + 1}</td>
              <td className="px-2 py-1 font-mono">
                <span className="flex items-center gap-1">
                  {r.info?.primaryKey && <KeyRound className="size-3 text-amber-500" />}
                  {r.def.name}
                </span>
              </td>
              <td className="px-2 py-1 font-mono">{r.def.dataType}</td>
              <td className="px-2 py-1">{r.def.nullable ? "sì" : "NOT NULL"}</td>
              <td className="max-w-48 truncate px-2 py-1 font-mono" title={dflt(r.def.default)}>
                {dflt(r.def.default)}
              </td>
              <td className="px-2 py-1">{[r.def.autoIncrement && "auto", r.info?.generated && "generata"].filter(Boolean).join(" ")}</td>
              <td className="max-w-64 truncate px-2 py-1 text-zinc-500" title={r.def.comment ?? ""}>
                {r.def.comment}
              </td>
              <td className="px-1 text-right whitespace-nowrap opacity-0 group-hover:opacity-100">
                {editable && r.info && r.status !== "dropped" && (
                  <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Modifica" onClick={() => edit(r.info)}>
                    <Pencil className="size-3" />
                  </button>
                )}
                {editable && r.info && (
                  <button className="rounded p-1 text-red-600 hover:bg-red-100 dark:hover:bg-red-950" title={r.status === "dropped" ? "Ripristina" : "Elimina colonna"} onClick={() => toggleDrop(r.info.name)}>
                    {r.status === "dropped" ? <Undo2 className="size-3" /> : <Trash2 className="size-3" />}
                  </button>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <h3 className="mb-1 flex items-center gap-2 font-semibold">Indici</h3>
      <ResultGrid result={info.indexes} height={Math.min(36 + info.indexes.rows.length * 26, 260)} />
      {editable && indexNames.length > 0 && (
        <div className="mt-1 flex flex-wrap gap-1 text-xs">
          <span className="text-zinc-500">Elimina indice:</span>
          {indexNames
            .filter((n) => n !== "PRIMARY" && !n.endsWith("_pkey"))
            .map((n) => {
              const marked = ops.some((o) => o.op === "dropIndex" && o.name === n);
              return (
                <button
                  key={n}
                  className={`rounded border px-1.5 font-mono ${marked ? "border-red-400 bg-red-50 text-red-700 line-through dark:bg-red-950" : "border-zinc-300 hover:border-red-400 dark:border-zinc-700"}`}
                  onClick={() => setOps(marked ? ops.filter((o) => !(o.op === "dropIndex" && o.name === n)) : [...ops, { op: "dropIndex", name: n }])}
                >
                  {n}
                </button>
              );
            })}
        </div>
      )}
      <h3 className="mt-4 mb-1 font-semibold">Chiavi esterne</h3>
      <ResultGrid result={info.foreignKeys} height={Math.min(36 + Math.max(info.foreignKeys.rows.length, 1) * 26, 260)} />
    </div>
  );
}
