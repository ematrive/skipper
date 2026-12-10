import { Loader2, Search, Square } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { errMsg, toolsApi, type ConnectionConfig, type ResultSet, type StructMatch, type StructSearch } from "../../lib/api";
import { Highlight } from "../../lib/highlight";
import { confirmProd } from "../../lib/prodConfirm";
import { useTableColumns } from "../../lib/colwidths";
import { buildWhere, type Dialect, type FilterState } from "../../lib/sqlbuild";

interface Match {
  table: string;
  columns: string[];
  result: ResultSet;
}

/** Finds a value in every table of the schema; results stream in table by table. */
export function SearchView({
  conn,
  schema,
  onOpen,
  onOpenObject,
}: {
  conn: ConnectionConfig;
  schema: string;
  onOpen: (table: string, f: { filter: FilterState; where: string }) => void;
  onOpenObject: (name: string, kind: "table" | "view" | "procedure" | "function" | "trigger") => void;
}) {
  const [mode, setMode] = useState<"data" | "structure">("data");
  const [structRes, setStructRes] = useState<{ term: string; res: StructSearch } | null>(null);
  const [structBusy, setStructBusy] = useState(false);
  const [term, setTerm] = useState("");
  const [exact, setExact] = useState(false);
  const [running, setRunning] = useState<string | null>(null);
  const [progress, setProgress] = useState<{ done: number; total: number; table: string } | null>(null);
  const [matches, setMatches] = useState<Match[]>([]);
  const [errors, setErrors] = useState<string[]>([]);
  const [summary, setSummary] = useState<string | null>(null);
  const jobRef = useRef<string | null>(null);

  useEffect(
    () => () => {
      if (jobRef.current) toolsApi.jobCancel(jobRef.current);
    },
    [],
  );

  const searchStructure = async (t: string) => {
    setStructBusy(true);
    setErrors([]);
    try {
      setStructRes({ term: t, res: await toolsApi.searchStructure(conn.id, schema, t) });
    } catch (e) {
      setErrors([errMsg(e)]);
    } finally {
      setStructBusy(false);
    }
  };

  const start = async () => {
    const t = term.trim();
    if (mode === "structure") {
      if (t) searchStructure(t);
      return;
    }
    if (!t || running) return;
    if (!exact && conn.production) {
      const ok = await confirmProd({
        action: "Cercare con «contiene»",
        target: conn.name,
        detail: "La ricerca parziale legge per intero ogni tabella (una alla volta): su database grandi può caricare il server. In alternativa usa «valore esatto», che sfrutta gli indici.",
        button: "Cerca comunque",
      });
      if (!ok) return;
    }
    const id = crypto.randomUUID();
    jobRef.current = id;
    setRunning(id);
    setMatches([]);
    setErrors([]);
    setSummary(null);
    try {
      await toolsApi.searchStart(conn.id, id, { schema, term: t, exact, limitPerTable: 20 }, (e) => {
        if (jobRef.current !== id) return;
        if (e.event === "progress") setProgress(e);
        else if (e.event === "match") setMatches((m) => [...m, e]);
        else if (e.event === "tableError") setErrors((x) => [...x, e.table ? `${e.table}: ${e.message}` : e.message]);
        else {
          setRunning(null);
          setProgress(null);
          jobRef.current = null;
          setSummary(`${e.matches} risultati in ${e.tables} tabelle · ${(e.elapsedMs / 1000).toFixed(1)} s${e.cancelled ? " · interrotta" : ""}`);
        }
      });
    } catch (e) {
      setErrors([errMsg(e)]);
      setRunning(null);
    }
  };

  const open = (m: Match, row: (string | null)[]) => {
    // Filter the table on the first matching column's value.
    const needle = term.trim().toLowerCase();
    let ci = m.result.columns.findIndex((c, i) => m.columns.includes(c.name) && (row[i] ?? "").toLowerCase().includes(needle));
    if (ci < 0) ci = m.result.columns.findIndex((c) => m.columns.includes(c.name));
    const col = m.result.columns[Math.max(ci, 0)];
    const value = row[Math.max(ci, 0)];
    const filter: FilterState = { join: "AND", raw: "", conds: [value === null ? { col: col.name, op: "null", value: "" } : { col: col.name, op: "eq", value }] };
    onOpen(m.table, { filter, where: buildWhere(conn.kind as Dialect, filter, { [col.name]: col.typeName }) });
  };

  const needle = term.trim().toLowerCase();

  return (
    <div className="flex h-full min-h-0 flex-col">
      <form
        className="flex items-center gap-2 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800"
        onSubmit={(e) => {
          e.preventDefault();
          start();
        }}
      >
        <span className="font-semibold">Cerca in {schema}</span>
        <div className="flex shrink-0 overflow-hidden rounded-md border border-zinc-300 dark:border-zinc-700">
          {(
            [
              ["data", "Dati", "Cerca un valore nelle righe di tutte le tabelle"],
              ["structure", "Struttura", "Cerca nei nomi di tabelle, colonne, indici, chiavi esterne e nelle definizioni di viste, procedure, funzioni e trigger"],
            ] as const
          ).map(([m, label, title]) => (
            <button
              key={m}
              type="button"
              title={title}
              className={`px-2.5 py-1 text-xs ${mode === m ? "bg-zinc-200 font-semibold dark:bg-zinc-700" : "text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"}`}
              onClick={() => setMode(m)}
            >
              {label}
            </button>
          ))}
        </div>
        <div className="relative w-96">
          <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
          <input
            autoFocus
            className="field py-1 pl-7 font-mono"
            placeholder={mode === "data" ? "valore da cercare (es. codice ordine, email)" : "nome o testo (es. customer_id, orders, ON DELETE)"}
            value={term}
            onChange={(e) => setTerm(e.target.value)}
          />
        </div>
        {mode === "data" && (
          <label className="flex items-center gap-1 text-xs">
            <input type="checkbox" checked={exact} onChange={(e) => setExact(e.target.checked)} /> valore esatto (usa gli indici)
          </label>
        )}
        {mode === "structure" ? (
          <button type="submit" className="btn btn-primary px-2 py-1 text-xs" disabled={!term.trim() || structBusy}>
            {structBusy && <Loader2 className="size-3.5 animate-spin" />} Cerca
          </button>
        ) : running ? (
          <button type="button" className="btn btn-danger px-2 py-1 text-xs" onClick={() => toolsApi.jobCancel(running)}>
            <Square className="size-3.5" /> Interrompi
          </button>
        ) : (
          <button type="submit" className="btn btn-primary px-2 py-1 text-xs" disabled={!term.trim()}>
            Cerca
          </button>
        )}
        {mode === "data" && progress && (
          <span className="flex items-center gap-1.5 truncate text-xs text-zinc-500">
            <Loader2 className="size-3.5 animate-spin" /> {progress.done + 1}/{progress.total} · {progress.table}
          </span>
        )}
        {mode === "data" && summary && <span className="text-xs text-zinc-500">{summary}</span>}
        {mode === "structure" && structRes && (
          <span className="text-xs text-zinc-500">
            {structRes.res.matches.length}
            {structRes.res.truncated ? "+" : ""} risultati
          </span>
        )}
      </form>
      {errors.length > 0 && (
        <div className="max-h-24 overflow-auto bg-amber-50 px-3 py-1 text-xs text-amber-800 select-text dark:bg-amber-950 dark:text-amber-300">
          {errors.map((e, i) => (
            <div key={i}>{e}</div>
          ))}
        </div>
      )}
      {mode === "structure" ? (
        <StructureResults r={structRes} onOpen={onOpenObject} />
      ) : (
      <div className="min-h-0 flex-1 overflow-auto p-3">
        {!matches.length && !running && !summary && (
          <p className="text-zinc-500">
            Cerca il valore in tutte le colonne di testo (e in quelle numeriche se è un numero) di ogni tabella. Fino a 20 righe per tabella; clic su una riga
            per aprire la tabella filtrata.
          </p>
        )}
        {matches.map((m) => (
          <div key={m.table} className="mb-4">
            <h3 className="mb-1 font-mono font-semibold">
              {m.table} <span className="font-sans text-xs font-normal text-zinc-500">({m.result.rows.length}{m.result.rows.length >= 20 ? "+" : ""} righe)</span>
            </h3>
            <div className="overflow-auto rounded border border-zinc-200 dark:border-zinc-800">
              <MatchTable m={m} needle={needle} onOpen={(r) => open(m, r)} />
            </div>
          </div>
        ))}
      </div>
      )}
    </div>
  );
}

const SECTIONS: { kinds: StructMatch["kind"][]; label: string }[] = [
  { kinds: ["table", "view"], label: "Tabelle e viste" },
  { kinds: ["column"], label: "Colonne" },
  { kinds: ["index"], label: "Indici" },
  { kinds: ["foreignKey"], label: "Chiavi esterne" },
  { kinds: ["procedure", "function"], label: "Procedure e funzioni" },
  { kinds: ["trigger"], label: "Trigger" },
];
const KIND_LABEL: Record<StructMatch["kind"], string> = {
  table: "tabella",
  view: "vista",
  column: "colonna",
  index: "indice",
  foreignKey: "chiave esterna",
  procedure: "procedura",
  function: "funzione",
  trigger: "trigger",
};
const FIELD_LABEL: Record<StructMatch["field"], string> = { nome: "nel nome", dettaglio: "nel tipo/dettaglio", commento: "nel commento", definizione: "nella definizione" };

function StructureResults({ r, onOpen }: { r: { term: string; res: StructSearch } | null; onOpen: (name: string, kind: "table" | "view" | "procedure" | "function" | "trigger") => void }) {
  if (!r) {
    return (
      <p className="p-3 text-zinc-500">
        Cerca il testo nei nomi di tabelle, viste, colonne, indici e chiavi esterne, nei tipi, nei commenti e nei valori di default, e dentro le definizioni di
        viste, procedure, funzioni e trigger (utile per sapere dove viene usata una tabella o una colonna). Legge solo il catalogo: è immediata e non pesa sul
        server. Clic su un risultato per aprire l'oggetto.
      </p>
    );
  }
  const q = r.term;
  if (!r.res.matches.length) return <p className="p-3 text-zinc-500">Nessun oggetto contiene «{q}».</p>;
  return (
    <div className="min-h-0 flex-1 overflow-auto p-3">
      {r.res.warnings.length > 0 && (
        <p className="mb-2 text-xs text-amber-700 dark:text-amber-400">Alcune parti del catalogo non sono leggibili con questo utente: {r.res.warnings.join(" · ")}</p>
      )}
      {r.res.truncated && <p className="mb-2 text-xs text-amber-700 dark:text-amber-400">Mostrati i primi {r.res.matches.length} risultati: affina la ricerca.</p>}
      {SECTIONS.map((s) => {
        const items = r.res.matches.filter((m) => s.kinds.includes(m.kind));
        if (!items.length) return null;
        return (
          <div key={s.label} className="mb-4">
            <h3 className="mb-1 text-xs font-semibold tracking-wide text-zinc-500 uppercase">
              {s.label} ({items.length})
            </h3>
            <div className="overflow-hidden rounded border border-zinc-200 dark:border-zinc-800">
              {items.map((m, i) => (
                <button
                  key={i}
                  className="flex w-full items-baseline gap-2 border-t border-zinc-100 px-2 py-1 text-left first:border-t-0 hover:bg-sky-50 dark:border-zinc-800 dark:hover:bg-sky-950"
                  onClick={() => onOpen(m.object, m.objectKind as "table")}
                  title={`Apri ${m.objectKind === "view" ? "la vista" : m.objectKind === "table" ? "la tabella" : "la definizione"} ${m.object}`}
                >
                  <span className="w-24 shrink-0 text-xs text-zinc-500">{KIND_LABEL[m.kind]}</span>
                  <span className="shrink-0 font-mono">
                    {m.name ? (
                      <>
                        <span className="text-zinc-500">
                          {m.object}.
                        </span>
                        <Highlight text={m.name} q={m.field === "nome" ? q : ""} />
                      </>
                    ) : (
                      <Highlight text={m.object} q={m.field === "nome" ? q : ""} />
                    )}
                  </span>
                  {m.detail && (
                    <span className="min-w-0 truncate font-mono text-xs text-zinc-500">
                      <Highlight text={m.detail} q={m.field === "dettaglio" ? q : ""} />
                    </span>
                  )}
                  {m.snippet && (
                    <span className="min-w-0 flex-1 truncate font-mono text-xs text-zinc-600 dark:text-zinc-400" title={m.snippet}>
                      <Highlight text={m.snippet} q={q} />
                    </span>
                  )}
                  {m.field !== "nome" && <span className="ml-auto shrink-0 text-[10px] text-zinc-400">{FIELD_LABEL[m.field]}</span>}
                </button>
              ))}
            </div>
          </div>
        );
      })}
    </div>
  );
}

function MatchTable({ m, needle, onOpen }: { m: Match; needle: string; onOpen: (row: (string | null)[]) => void }) {
  const ids = m.result.columns.map((c, i) => `${c.name}#${i}`);
  const tc = useTableColumns(
    ids,
    ids.map(() => 160),
  );
  return (
    <table ref={tc.tableRef} style={tc.tableStyle} className="rtable text-left text-xs">
      <colgroup>{tc.cols}</colgroup>
      <thead className="bg-zinc-100 dark:bg-zinc-900">
        <tr>
          {m.result.columns.map((c, i) => (
            <th key={ids[i]} className={`px-2 py-1 ${m.columns.includes(c.name) ? "" : "font-normal text-zinc-500"}`}>
              {c.name}
              {tc.handle(i)}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {m.result.rows.map((r, i) => (
          <tr key={i} className="cursor-pointer border-t border-zinc-100 hover:bg-sky-50 dark:border-zinc-800 dark:hover:bg-sky-950" onClick={() => onOpen(r)}>
            {r.map((v, j) => {
              const hit = v !== null && m.columns.includes(m.result.columns[j].name) && v.toLowerCase().includes(needle);
              return (
                <td key={j} className={`px-2 py-0.5 font-mono ${hit ? "bg-amber-100 dark:bg-amber-900/50" : ""}`} title={v ?? "NULL"}>
                  {v ?? <span className="text-zinc-400 italic">NULL</span>}
                </td>
              );
            })}
          </tr>
        ))}
      </tbody>
    </table>
  );
}
