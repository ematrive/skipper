import { Loader2, Play, Square } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { errMsg, redisToolsApi, type ConnectionConfig, type MemoryReport, type RBytes } from "../../lib/api";
import { confirmProd } from "../../lib/prodConfirm";
import { fmtBytes, fmtTtl } from "./format";
import { TypeBadge } from "./KeyBrowser";
import { useTableColumns } from "../../lib/colwidths";

const MEM_HEADS: [string, string, boolean][] = [
  ["prefix", "prefisso", false],
  ["bar", "", false],
  ["bytes", "memoria", true],
  ["keys", "chiavi", true],
  ["nottl", "senza TTL", true],
  ["types", "tipi", false],
];

type SortKey = "bytes" | "keys" | "noTtl";

/** Memory by key prefix, biggest keys, keys without TTL (SCAN-based, sampled). */
export function MemoryView({ conn, db, onOpenKey }: { conn: ConnectionConfig; db: number; onOpenKey: (k: RBytes) => void }) {
  const [pattern, setPattern] = useState("*");
  const [maxKeys, setMaxKeys] = useState(200_000);
  const [running, setRunning] = useState<string | null>(null);
  const [progress, setProgress] = useState<{ scanned: number; total: number } | null>(null);
  const [report, setReport] = useState<MemoryReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sort, setSort] = useState<SortKey>("bytes");
  const tc = useTableColumns(
    MEM_HEADS.map((h) => h[0]),
    [280, 200, 90, 90, 90, 200],
    "redis_memory",
  );
  const job = useRef<string | null>(null);

  useEffect(
    () => () => {
      if (job.current) redisToolsApi.stop(job.current);
    },
    [],
  );

  const start = async () => {
    if (conn.production) {
      const ok = await confirmProd({
        action: "Avviare l'analisi della memoria",
        target: conn.name,
        detail: `Scandisce fino a ${maxKeys.toLocaleString("it")} chiavi del DB ${db} con SCAN e MEMORY USAGE, a blocchi di 500 con brevi pause. Il carico è basso ma non nullo.`,
        button: "Avvia",
      });
      if (!ok) return;
    }
    const id = crypto.randomUUID();
    job.current = id;
    setRunning(id);
    setReport(null);
    setError(null);
    setProgress(null);
    try {
      await redisToolsApi.analyzeStart(conn.id, id, db, pattern, maxKeys, (e) => {
        if (job.current !== id) return;
        if (e.event === "progress") setProgress(e);
        else {
          if (e.event === "done") setReport(e.report);
          else setError(e.message);
          setRunning(null);
          job.current = null;
        }
      });
    } catch (e) {
      setError(errMsg(e));
      setRunning(null);
    }
  };

  const prefixes = useMemo(() => [...(report?.prefixes ?? [])].sort((a, b) => b[sort] - a[sort]), [report, sort]);
  const maxVal = Math.max(1, ...prefixes.map((p) => p[sort]));
  const fmt = (k: SortKey, v: number) => (k === "bytes" ? fmtBytes(v) : v.toLocaleString("it"));

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800">
        <span className="font-semibold">Analisi memoria DB {db}</span>
        <input className="field w-56 py-1 font-mono text-xs" value={pattern} onChange={(e) => setPattern(e.target.value)} title="Pattern delle chiavi da analizzare" />
        <select className="field w-auto py-1 text-xs" value={maxKeys} onChange={(e) => setMaxKeys(Number(e.target.value))}>
          {[10_000, 50_000, 200_000, 1_000_000].map((n) => (
            <option key={n} value={n}>
              max {n.toLocaleString("it")} chiavi
            </option>
          ))}
        </select>
        {running ? (
          <button className="btn btn-danger px-2 py-1 text-xs" onClick={() => redisToolsApi.stop(running)}>
            <Square className="size-3.5" /> Ferma (report parziale)
          </button>
        ) : (
          <button className="btn btn-primary px-2 py-1 text-xs" onClick={start}>
            <Play className="size-3.5" /> Analizza
          </button>
        )}
        {running && progress && (
          <span className="flex items-center gap-1.5 text-xs text-zinc-500">
            <Loader2 className="size-3.5 animate-spin" /> {progress.scanned.toLocaleString("it")} / {progress.total.toLocaleString("it")} chiavi
          </span>
        )}
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      <div className="min-h-0 flex-1 overflow-auto p-3">
        {!report && !running && (
          <p className="text-zinc-500">
            Raggruppa le chiavi per prefisso (le parti variabili come ID numerici, UUID e hash diventano *), mostra dove va la memoria, le chiavi più grandi
            e quelle senza scadenza. Usa SCAN, non blocca il server.
          </p>
        )}
        {report && (
          <>
            <div className="mb-4 grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-2">
              {[
                ["Chiavi analizzate", `${report.scanned.toLocaleString("it")} di ${report.totalKeys.toLocaleString("it")}`],
                ["Memoria (analizzate)", report.memoryUsage ? fmtBytes(report.bytes) : "n/d"],
                ["Senza scadenza", `${report.noTtl.toLocaleString("it")} (${report.scanned ? Math.round((report.noTtl / report.scanned) * 100) : 0}%)`],
                ["Prefissi", report.prefixes.length.toLocaleString("it")],
              ].map(([l, v]) => (
                <div key={l} className="rounded-lg border border-zinc-200 bg-white px-3 py-2 dark:border-zinc-800 dark:bg-zinc-900">
                  <div className="text-[11px] text-zinc-500">{l}</div>
                  <div className="font-mono text-base font-semibold">{v}</div>
                </div>
              ))}
            </div>
            {report.sampled && <p className="mb-2 text-xs text-amber-600">Analisi parziale: i valori riguardano solo le chiavi analizzate.</p>}
            {!report.memoryUsage && <p className="mb-2 text-xs text-amber-600">MEMORY USAGE non permesso a questo utente: dimensioni non disponibili.</p>}
            <div className="grid grid-cols-1 gap-4 2xl:grid-cols-[1fr_420px]">
              <div>
                <div className="mb-1 flex items-center gap-2">
                  <h3 className="font-semibold">Per prefisso</h3>
                  <span className="text-xs text-zinc-500">ordina per</span>
                  {(
                    [
                      ["bytes", "memoria"],
                      ["keys", "chiavi"],
                      ["noTtl", "senza TTL"],
                    ] as const
                  ).map(([k, l]) => (
                    <button key={k} className={`rounded px-1.5 text-xs ${sort === k ? "bg-zinc-200 dark:bg-zinc-800" : "text-zinc-500"}`} onClick={() => setSort(k)}>
                      {l}
                    </button>
                  ))}
                </div>
                <table ref={tc.tableRef} style={tc.tableStyle} className="rtable text-left text-xs">
                  <colgroup>{tc.cols}</colgroup>
                  <thead className="text-zinc-500">
                    <tr>
                      {MEM_HEADS.map(([id, label, right], i) => (
                        <th key={id} className={`py-1 font-normal ${right ? "px-2 text-right" : i ? "px-2" : ""}`}>
                          {label}
                          {tc.handle(i)}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {prefixes.slice(0, 200).map((p) => (
                      <tr key={p.prefix} className="border-t border-zinc-100 dark:border-zinc-800">
                        <td className="py-0.5 font-mono" title={p.prefix}>
                          {p.prefix}
                        </td>
                        <td>
                          <div className="h-2 rounded-r-sm bg-[#2a78d6] dark:bg-[#3987e5]" style={{ width: `${Math.max(1, (p[sort] / maxVal) * 100)}%` }} title={fmt(sort, p[sort])} />
                        </td>
                        <td className="px-2 text-right font-mono">{fmtBytes(p.bytes)}</td>
                        <td className="px-2 text-right font-mono">{p.keys.toLocaleString("it")}</td>
                        <td className={`px-2 text-right font-mono ${p.noTtl ? "" : "text-zinc-400"}`}>{p.noTtl.toLocaleString("it")}</td>
                        <td className="px-2 text-zinc-500">{Object.entries(p.types).map(([t, n]) => `${t} ${n}`).join(", ")}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <div>
                <h3 className="mb-1 font-semibold">Chiavi più grandi</h3>
                {report.biggest.map((b) => (
                  <button
                    key={b.key.text + (b.key.hex ?? "")}
                    className="flex w-full items-center gap-1.5 border-t border-zinc-100 py-0.5 text-left text-xs hover:bg-sky-50 dark:border-zinc-800 dark:hover:bg-sky-950"
                    onClick={() => onOpenKey(b.key)}
                    title="Apri nel browser chiavi"
                  >
                    <TypeBadge kind={b.kind} />
                    <span className="min-w-0 flex-1 truncate font-mono">{b.key.text}</span>
                    <span className="text-zinc-500">{b.ttlMs >= 0 ? fmtTtl(b.ttlMs) : ""}</span>
                    <span className="w-20 text-right font-mono">{fmtBytes(b.bytes)}</span>
                  </button>
                ))}
              </div>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
