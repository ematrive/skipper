import { RefreshCw, RotateCcw, Trash2 } from "lucide-react";
import { AiButton } from "../ai/AiButton";
import { analyzeLogs } from "./LogPanel";
import { useCallback, useEffect, useState } from "react";
import { errMsg, sinlogApi, type ConnectionConfig, type FailedJob, type QueueSummary } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { prodNote } from "../../lib/prodConfirm";
import { formatJson } from "../../lib/json";
import { useTableColumns } from "../../lib/colwidths";

const PAGE = 100;

function epoch(v: string | null | undefined) {
  const n = Number(v);
  return v && Number.isFinite(n) && n > 1e9 ? new Date(n * 1000).toLocaleString("it") : (v ?? "");
}

/** Laravel queues of a SinLog database: pending jobs and failed_jobs. */
export function QueuesView({ conn, schema }: { conn: ConnectionConfig; schema: string }) {
  const [sum, setSum] = useState<QueueSummary | null>(null);
  const [cls, setCls] = useState<string | null>(null);
  const [page, setPage] = useState<{ total: number; jobs: FailedJob[] } | null>(null);
  const [offset, setOffset] = useState(0);
  const [sel, setSel] = useState<Set<string>>(new Set());
  const [detail, setDetail] = useState<FailedJob | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const fj = useTableColumns(["sel", "id", "at", "job", "queue", "exc"], [32, 70, 160, 200, 110, 520], "failed_jobs");

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [s, p] = await Promise.all([sinlogApi.queueSummary(conn.id, schema), sinlogApi.failedJobs(conn.id, schema, cls, PAGE, offset)]);
      setSum(s);
      setPage(p);
      setSel(new Set());
      setError(null);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  }, [conn.id, schema, cls, offset]);

  useEffect(() => {
    load();
  }, [load]);

  const ids = () => [...sel].map(Number);
  const prodLine = conn.production ? `\n\n${prodNote(conn.name)}` : "";
  const prodTitle = conn.production ? "PRODUZIONE — " : "";

  const retry = async () => {
    const jobs = page!.jobs.filter((j) => sel.has(j.id));
    if (jobs.some((j) => !j.retryable))
      return setError("Alcuni job selezionati non usano la coda «database»: vanno riprovati con php artisan queue:retry sul server.");
    const ok = await confirmDialog({
      title: `${prodTitle}Riprovare ${jobs.length} job?`,
      body: `I job vengono rimessi in coda (tabella jobs, tentativi azzerati) e tolti da failed_jobs, come php artisan queue:retry.${prodLine}`,
      confirmLabel: "Riprova",
      danger: conn.production,
    });
    if (!ok) return;
    try {
      await sinlogApi.failedRetry(conn.id, schema, ids());
      load();
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const forget = async () => {
    const ok = await confirmDialog({
      title: `${prodTitle}Eliminare ${sel.size} job falliti?`,
      body: `Le righe vengono cancellate da failed_jobs (come queue:forget).${prodLine}`,
      confirmLabel: "Elimina",
      danger: true,
    });
    if (!ok) return;
    try {
      await sinlogApi.failedForget(conn.id, schema, ids());
      load();
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const pending = sum?.queues.rows.reduce((a, r) => a + Number(r[1] ?? 0), 0) ?? 0;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="font-semibold">Code Laravel — {schema}</span>
        <div className="flex-1" />
        <button className="btn px-2 py-1" onClick={load} title="Aggiorna">
          <RefreshCw className={`size-3.5 ${loading ? "animate-spin" : ""}`} />
        </button>
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      <div className="flex min-h-0 flex-1">
        <div className="w-72 shrink-0 overflow-auto border-r border-zinc-200 p-3 dark:border-zinc-800">
          <div className="mb-3 grid grid-cols-3 gap-2 text-center">
            {[
              ["in coda", pending, pending > 1000],
              ["falliti", sum?.failedTotal ?? 0, (sum?.failedTotal ?? 0) > 0],
              ["ultime 24h", sum?.failed24h ?? 0, (sum?.failed24h ?? 0) > 0],
            ].map(([l, v, bad]) => (
              <div key={String(l)} className="rounded-lg border border-zinc-200 bg-white p-2 dark:border-zinc-800 dark:bg-zinc-900">
                <div className={`font-mono text-lg font-semibold ${bad ? "text-red-600" : ""}`}>{String(v)}</div>
                <div className="text-[11px] text-zinc-500">{String(l)}</div>
              </div>
            ))}
          </div>
          <h3 className="mb-1 font-semibold">Code</h3>
          <table className="mb-4 w-full text-xs">
            <thead className="text-zinc-500">
              <tr>
                <th className="text-left">coda</th>
                <th className="pl-2 text-right">job</th>
                <th className="pl-2 text-right">in corso</th>
                <th className="pl-2 text-right">più vecchio</th>
              </tr>
            </thead>
            <tbody>
              {sum?.queues.rows.map((r) => (
                <tr key={r[0] ?? ""} className="border-b border-zinc-100 dark:border-zinc-800">
                  <td className="py-0.5 font-mono">{r[0]}</td>
                  <td className="text-right font-mono">{r[1]}</td>
                  <td className="text-right font-mono">{r[2]}</td>
                  <td className="text-right whitespace-nowrap">{epoch(r[3])}</td>
                </tr>
              ))}
              {sum && !sum.queues.rows.length && (
                <tr>
                  <td colSpan={4} className="py-1 text-zinc-500">
                    nessun job in coda (o tabella jobs assente)
                  </td>
                </tr>
              )}
            </tbody>
          </table>
          <h3 className="mb-1 font-semibold">Falliti per job</h3>
          <button className={`mb-1 w-full rounded px-2 py-1 text-left text-xs ${cls === null ? "bg-sky-100 dark:bg-sky-950" : "hover:bg-zinc-100 dark:hover:bg-zinc-900"}`} onClick={() => (setCls(null), setOffset(0))}>
            tutti
          </button>
          {sum?.failedByClass.rows.map((r) => (
            <button
              key={r[0] ?? "?"}
              className={`flex w-full items-center gap-2 rounded px-2 py-1 text-left text-xs ${cls === r[0] ? "bg-sky-100 dark:bg-sky-950" : "hover:bg-zinc-100 dark:hover:bg-zinc-900"}`}
              onClick={() => (setCls(r[0]), setOffset(0))}
              title={`ultimo: ${r[2]}`}
            >
              <span className="min-w-0 flex-1 truncate font-mono">{r[0] ?? "?"}</span>
              <span className="font-mono text-red-600">{r[1]}</span>
            </button>
          ))}
        </div>
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
            <button className="btn px-2 py-1 text-xs" disabled={!sel.size} onClick={retry}>
              <RotateCcw className="size-3.5" /> Riprova ({sel.size})
            </button>
            <button className="btn btn-danger px-2 py-1 text-xs" disabled={!sel.size} onClick={forget}>
              <Trash2 className="size-3.5" /> Elimina
            </button>
            <span className="ml-auto text-zinc-500">
              {page ? `${offset + 1}–${Math.min(offset + PAGE, page.total)} di ${page.total}` : ""}
            </span>
            <button className="btn px-2 py-0.5" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - PAGE))}>
              ‹
            </button>
            <button className="btn px-2 py-0.5" disabled={!page || offset + PAGE >= page.total} onClick={() => setOffset(offset + PAGE)}>
              ›
            </button>
          </div>
          <div className={`min-h-0 overflow-auto ${detail ? "h-1/2 shrink-0" : "flex-1"}`}>
            <table ref={fj.tableRef} style={fj.tableStyle} className="rtable text-left text-xs">
              <colgroup>{fj.cols}</colgroup>
              <thead className="sticky top-0 bg-zinc-100 dark:bg-zinc-900">
                <tr>
                  <th className="px-2 py-1">
                    <input
                      type="checkbox"
                      checked={!!page?.jobs.length && sel.size === page.jobs.length}
                      onChange={(e) => setSel(e.target.checked ? new Set(page?.jobs.map((j) => j.id)) : new Set())}
                    />
                  </th>
                  {["ID", "Fallito il", "Job", "Coda", "Eccezione"].map((h, i) => (
                    <th key={h} className="px-2 py-1">
                      {h}
                      {fj.handle(i + 1)}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {page?.jobs.map((j) => (
                  <tr
                    key={j.id}
                    className={`cursor-pointer border-b border-zinc-100 dark:border-zinc-800 ${detail?.id === j.id ? "bg-sky-50 dark:bg-sky-950" : "hover:bg-zinc-50 dark:hover:bg-zinc-900"}`}
                    onClick={() => setDetail(j)}
                  >
                    <td className="px-2 py-1" onClick={(e) => e.stopPropagation()}>
                      <input
                        type="checkbox"
                        checked={sel.has(j.id)}
                        onChange={(e) => {
                          const n = new Set(sel);
                          if (e.target.checked) n.add(j.id);
                          else n.delete(j.id);
                          setSel(n);
                        }}
                      />
                    </td>
                    <td className="px-2 py-1 font-mono">{j.id}</td>
                    <td className="px-2 py-1 whitespace-nowrap">{j.failedAt}</td>
                    <td className="truncate px-2 py-1 font-mono" title={j.job}>
                      {j.job.split("\\").pop()}
                    </td>
                    <td className="truncate px-2 py-1">
                      {j.queue}
                      {!j.retryable && <span className="ml-1 text-amber-600">({j.connection})</span>}
                    </td>
                    <td className="truncate px-2 py-1 text-red-700 dark:text-red-400" title={j.exceptionHead}>
                      {j.exceptionHead}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            {page && !page.jobs.length && <p className="p-6 text-center text-zinc-500">Nessun job fallito 🎉</p>}
          </div>
          {detail && (
            <div className="grid min-h-0 flex-1 grid-cols-2 border-t border-zinc-200 dark:border-zinc-800">
              <div className="relative min-h-0">
                <pre className="h-full overflow-auto border-r border-zinc-200 p-3 font-mono text-[11px] whitespace-pre-wrap text-red-800 select-text dark:border-zinc-800 dark:text-red-300">
                  {detail.exception}
                </pre>
                <span className="absolute top-2 right-4">
                  <AiButton
                    conn={conn}
                    title="Analizza l'eccezione del job con l'Assistente: causa probabile e cosa controllare prima di riprovarlo"
                    onPanel={() =>
                      analyzeLogs(conn, `job fallito ${detail.job}`, [`Job: ${detail.job} · coda ${detail.queue} (${detail.connection}) · fallito il ${detail.failedAt}`, "Eccezione:", ...detail.exception.slice(0, 30_000).split("\n"), "", "Payload (inizio):", detail.payload.slice(0, 8_000)], 2000)
                    }
                    className="btn bg-white px-2 py-0.5 text-xs text-violet-700 dark:bg-zinc-900 dark:text-violet-300"
                  >
                    Analizza
                  </AiButton>
                </span>
              </div>
              <pre className="overflow-auto p-3 font-mono text-[11px] whitespace-pre-wrap select-text">{formatJson(detail.payload) ?? detail.payload}</pre>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
