import { save } from "@tauri-apps/plugin-dialog";
import { ArrowRight, BookmarkPlus, Download, Loader2, Save } from "lucide-react";
import { useEffect, useState } from "react";
import { serverPrefix, api, errMsg, sqlApi, withHostKeyPrompt, type ColumnInfo, type ConnectionConfig } from "../../lib/api";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { prodNote } from "../../lib/prodConfirm";
import { profilesApi, type MappedProfileRequest } from "../../lib/profiles";
import { defaultFileName, startJob } from "../../lib/jobs";
import { Modal } from "../../lib/Modal";
import { supports } from "../../lib/capabilities";

type Format = "csv" | "json" | "sql";

export function ExportDialog({
  conn,
  schema,
  sql,
  name,
  tableName,
  onClose,
}: {
  conn: ConnectionConfig;
  schema: string | null;
  sql: string;
  /** Used for the default file name. */
  name: string;
  tableName?: string;
  onClose: () => void;
}) {
  const [format, setFormat] = useState<Format>("csv");
  const [sep, setSep] = useState(",");
  const [table, setTable] = useState(tableName ?? name);

  const start = async () => {
    const path = await save({
      defaultPath: defaultFileName([conn.name, name], format),
      filters: [{ name: format.toUpperCase(), extensions: [format] }],
    });
    if (!path) return;
    startJob("export_start", `Export ${name} (${format.toUpperCase()})`, "rows", {
      id: conn.id,
      request: { schema, sql, format, path, tableName: table, separator: sep },
    });
    onClose();
  };

  return (
    <Modal
      title={`Esporta — ${name}`}
      help="backup-e-trasferimenti#esportare-una-tabella-o-una-query"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-primary" onClick={start}>
            <Download className="size-4" /> Scegli file ed esporta
          </button>
        </>
      }
    >
      <p className="mb-3 text-zinc-600 dark:text-zinc-300">Esporta tutte le righe (non solo quelle visualizzate), leggendole a blocchi.</p>
      <pre className="mb-3 max-h-24 overflow-auto rounded bg-zinc-100 p-2 font-mono text-xs whitespace-pre-wrap select-text dark:bg-zinc-800">{sql}</pre>
      <div className="flex gap-3">
        <label className="flex-1">
          <span className="label">Formato</span>
          <select className="field" value={format} onChange={(e) => setFormat(e.target.value as Format)}>
            <option value="csv">CSV (Excel, Numbers)</option>
            <option value="json">JSON</option>
            <option value="sql">SQL INSERT</option>
          </select>
        </label>
        {format === "csv" && (
          <label className="w-40">
            <span className="label">Separatore</span>
            <select className="field" value={sep} onChange={(e) => setSep(e.target.value)}>
              <option value=",">virgola</option>
              <option value=";">punto e virgola</option>
              <option value={"\t"}>tabulazione</option>
            </select>
          </label>
        )}
        {format === "sql" && (
          <label className="flex-1">
            <span className="label">Tabella nelle INSERT</span>
            <input className="field font-mono" value={table} onChange={(e) => setTable(e.target.value)} />
          </label>
        )}
      </div>
    </Modal>
  );
}

const RULES = [
  { value: "none", label: "copia" },
  { value: "email", label: "email finta" },
  { value: "name", label: "nome finto" },
  { value: "phone", label: "telefono finto" },
  { value: "hash", label: "hash" },
  { value: "null", label: "NULL" },
  { value: "fixed", label: "valore fisso" },
];

interface MapRow {
  source: string;
  target: string;
  rule: string;
  fixed: string;
}

export function CopyDialog({
  conn,
  schema,
  table,
  filter,
  initialTarget,
  initialRequest,
  profile,
  onClose,
}: {
  conn: ConnectionConfig;
  schema: string;
  table: string;
  filter: string;
  /** Preselected destination (from the quick copy). */
  initialTarget?: { connId: string; schema: string; table: string };
  /** Mapping, rules and options of a copy profile being edited. */
  initialRequest?: MappedProfileRequest;
  profile?: { id: string; name: string };
  onClose: () => void;
}) {
  const [conns, setConns] = useState<ConnectionConfig[]>([]);
  const [targetId, setTargetId] = useState(initialTarget?.connId ?? "");
  const [schemas, setSchemas] = useState<string[]>([]);
  const [tSchema, setTSchema] = useState("");
  const [tables, setTables] = useState<string[]>([]);
  const [tTable, setTTable] = useState("");
  const [srcCols, setSrcCols] = useState<ColumnInfo[]>([]);
  const [tCols, setTCols] = useState<ColumnInfo[]>([]);
  const [map, setMap] = useState<MapRow[]>([]);
  const [where, setWhere] = useState(filter);
  const [truncate, setTruncate] = useState(initialRequest?.truncate ?? false);
  const [noFk, setNoFk] = useState(initialRequest?.disableFk ?? false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const target = conns.find((c) => c.id === targetId);

  useEffect(() => {
    api.listConnections().then((cs) => setConns(cs.filter((c) => supports(c.kind, "copy"))));
    sqlApi.describeTable(conn.id, schema, table).then((i) => setSrcCols(i.columns), (e) => setError(errMsg(e)));
  }, [conn.id, schema, table]);

  // Target connection → schemas (opens the connection if needed).
  useEffect(() => {
    if (!targetId) return;
    setLoading(true);
    setError(null);
    setSchemas([]);
    setTables([]);
    setTTable("");
    withHostKeyPrompt(() => sqlApi.listSchemas(targetId))
      .then((s) => {
        setSchemas(s.schemas);
        const wanted = initialTarget?.connId === targetId ? initialTarget.schema : undefined;
        setTSchema(
          wanted && s.schemas.includes(wanted)
            ? wanted
            : targetId === conn.id
              ? schema
              : s.current && s.schemas.includes(s.current)
                ? s.current
                : (s.schemas[0] ?? ""),
        );
      }, (e) => setError(errMsg(e)))
      .finally(() => setLoading(false));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [targetId, conn.id, schema]);

  useEffect(() => {
    if (!targetId || !tSchema) return;
    sqlApi.listObjects(targetId, tSchema).then(
      (os) => {
        const names = os.filter((o) => o.kind === "table").map((o) => o.name);
        setTables(names);
        const wanted = initialTarget?.connId === targetId && initialTarget.schema === tSchema ? initialTarget.table : table;
        setTTable(names.includes(wanted) && !(targetId === conn.id && tSchema === schema && wanted === table) ? wanted : "");
      },
      (e) => setError(errMsg(e)),
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [targetId, tSchema, table, conn.id, schema]);

  useEffect(() => {
    if (!targetId || !tSchema || !tTable) return setTCols([]);
    sqlApi.describeTable(targetId, tSchema, tTable).then((i) => setTCols(i.columns), (e) => setError(errMsg(e)));
  }, [targetId, tSchema, tTable]);

  // Auto-map columns by name (or as saved in the profile being edited).
  useEffect(() => {
    const saved = initialRequest && tTable === initialRequest.targetTable ? initialRequest.columns : null;
    setMap(
      srcCols.map((c) => {
        const p = saved?.find((x) => x.source === c.name);
        if (saved)
          return {
            source: c.name,
            target: p && tCols.some((t) => t.name === p.target) ? p.target : "",
            rule: p?.rule.type ?? "none",
            fixed: p?.rule.value ?? "",
          };
        return { source: c.name, target: tCols.find((t) => t.name.toLowerCase() === c.name.toLowerCase() && !t.generated)?.name ?? "", rule: "none", fixed: "" };
      }),
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [srcCols, tCols]);

  const mapped = map.filter((m) => m.target);
  const sameTable = targetId === conn.id && tSchema === schema && tTable === table;

  const start = async () => {
    const tgt = target!;
    const body =
      `${mapped.length} colonne da ${conn.name} · ${schema}.${table}\na ${tgt.name} · ${tSchema}.${tTable}` +
      (where.trim() ? `\nfiltro: WHERE ${where}` : "") +
      (truncate ? `\n\nLa tabella di destinazione verrà SVUOTATA prima della copia.` : "") +
      (tgt.production ? `\n\n${prodNote(tgt.name)}` : "");
    const ok = await confirmDialog({ title: `${tgt.production ? "PRODUZIONE — " : ""}Avviare la copia?`, body, confirmLabel: "Copia", danger: truncate || tgt.production });
    if (!ok) return;
    startJob("copy_start", `Copia ${table} → ${tgt.name}/${tTable}`, "rows", { id: conn.id, targetId, request: request() });
    onClose();
  };

  const request = (): MappedProfileRequest => ({
    sourceSchema: schema,
    sourceTable: table,
    filter: where.trim() || null,
    targetSchema: tSchema,
    targetTable: tTable,
    columns: mapped.map((m) => ({
      source: m.source,
      target: m.target,
      rule: m.rule === "fixed" ? { type: "fixed", value: m.fixed } : { type: m.rule },
    })),
    truncate,
    disableFk: noFk,
  });

  /** Mapping, anonymisation, filter and options saved as a copy profile. */
  const saveProfile = async (update: boolean) => {
    let name = profile?.name ?? "";
    if (!update) {
      const v = await formDialog({
        title: "Salva come profilo di copia",
        body: "Lo ritrovi in «Profili di copia» nella barra laterale e in ⌘K, per rilanciarlo con un clic.",
        fields: [{ name: "name", label: "Nome", value: name || `${table} → ${target?.name ?? ""}`, placeholder: "es. clienti PROD → staging anonimizzati" }],
        confirmLabel: "Salva",
      });
      if (!v?.name.trim()) return;
      name = v.name.trim();
    }
    await profilesApi.upsert({ id: update ? profile!.id : undefined, name, data: { kind: "mapped", sourceId: conn.id, targetId, request: request() } });
    onClose();
  };

  return (
    <Modal
      wide
      title={`Copia ${schema}.${table} in un'altra tabella`}
      help="backup-e-trasferimenti#copiare-dati-tra-connessioni"
      onClose={onClose}
      footer={
        <>
          <button className="btn mr-auto" disabled={!tTable || !mapped.length || sameTable} onClick={() => saveProfile(false)} title="Salva mappatura, anonimizzazione e filtro per rilanciare questa copia con un clic">
            <BookmarkPlus className="size-4" /> {profile ? "Salva come nuovo…" : "Salva come profilo…"}
          </button>
          {profile && (
            <button className="btn" disabled={!tTable || !mapped.length || sameTable} onClick={() => saveProfile(true)}>
              <Save className="size-4" /> Aggiorna «{profile.name}»
            </button>
          )}
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-primary" disabled={!tTable || !mapped.length || sameTable} onClick={start}>
            <ArrowRight className="size-4" /> Avvia copia
          </button>
        </>
      }
    >
      <div className="mb-3 grid grid-cols-3 gap-3">
        <label>
          <span className="label">Connessione di destinazione</span>
          <select className="field" value={targetId} onChange={(e) => setTargetId(e.target.value)}>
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
          <select className="field" value={tSchema} onChange={(e) => setTSchema(e.target.value)} disabled={!schemas.length}>
            {schemas.map((s) => (
              <option key={s} value={s}>
                {s}
              </option>
            ))}
          </select>
        </label>
        <label>
          <span className="label">Tabella (deve esistere)</span>
          <select className="field" value={tTable} onChange={(e) => setTTable(e.target.value)} disabled={!tables.length}>
            <option value="">—</option>
            {tables.map((t) => (
              <option key={t} value={t}>
                {t}
              </option>
            ))}
          </select>
        </label>
      </div>
      {loading && <Loader2 className="mb-2 size-4 animate-spin" />}
      {error && <p className="mb-3 rounded bg-red-50 p-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      {sameTable && <p className="mb-3 text-amber-600">Sorgente e destinazione coincidono.</p>}
      {tCols.length > 0 && (
        <table className="mb-3 w-full text-left text-xs">
          <thead className="bg-zinc-100 dark:bg-zinc-800">
            <tr>
              <th className="px-2 py-1">Colonna sorgente</th>
              <th className="px-2 py-1">Colonna destinazione</th>
              <th className="px-2 py-1">Anonimizzazione</th>
            </tr>
          </thead>
          <tbody>
            {map.map((m, i) => {
              const set = (patch: Partial<MapRow>) => setMap(map.map((x, j) => (j === i ? { ...x, ...patch } : x)));
              return (
                <tr key={m.source} className={`border-b border-zinc-100 dark:border-zinc-800 ${m.target ? "" : "opacity-50"}`}>
                  <td className="px-2 py-1 font-mono">{m.source}</td>
                  <td className="px-2 py-1">
                    <select className="field py-0.5 font-mono text-xs" value={m.target} onChange={(e) => set({ target: e.target.value })}>
                      <option value="">(non copiare)</option>
                      {tCols
                        .filter((t) => !t.generated)
                        .map((t) => (
                          <option key={t.name} value={t.name}>
                            {t.name} ({t.dataType})
                          </option>
                        ))}
                    </select>
                  </td>
                  <td className="flex gap-1 px-2 py-1">
                    <select className="field py-0.5 text-xs" value={m.rule} onChange={(e) => set({ rule: e.target.value })} disabled={!m.target}>
                      {RULES.map((r) => (
                        <option key={r.value} value={r.value}>
                          {r.label}
                        </option>
                      ))}
                    </select>
                    {m.rule === "fixed" && <input className="field py-0.5 text-xs" value={m.fixed} onChange={(e) => set({ fixed: e.target.value })} />}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      <label className="mb-3 block">
        <span className="label">Filtro sorgente (WHERE, opzionale)</span>
        <input className="field font-mono" value={where} onChange={(e) => setWhere(e.target.value)} placeholder="es. created_at >= '2026-01-01'" />
      </label>
      <div className="flex flex-wrap gap-4">
        <label className="flex items-center gap-1.5">
          <input type="checkbox" checked={truncate} onChange={(e) => setTruncate(e.target.checked)} /> svuota la destinazione prima
        </label>
        {target && target.kind !== "postgres" && (
          <label className="flex items-center gap-1.5">
            <input type="checkbox" checked={noFk} onChange={(e) => setNoFk(e.target.checked)} /> disattiva controlli chiavi esterne
          </label>
        )}
      </div>
      <p className="mt-3 text-xs text-zinc-500">
        Le righe vengono inserite a blocchi, ognuno in una transazione: se un blocco fallisce, quelli precedenti restano copiati. L'anonimizzazione è
        deterministica (stesso valore → stesso risultato), quindi i collegamenti fra tabelle anonimizzate restano coerenti.
      </p>
    </Modal>
  );
}
