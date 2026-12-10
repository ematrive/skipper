import { RefreshCw, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { errMsg, redisToolsApi, type ConnectionConfig, type LaravelQueue, type QueueJob, type QueuePart } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { prodNote } from "../../lib/prodConfirm";
import { formatJson } from "../../lib/json";
import { phpUnserialize } from "../../lib/phpunserialize";
import { PhpTree } from "./PhpTree";
import { useTableColumns } from "../../lib/colwidths";

const PARTS: { part: QueuePart; label: string }[] = [
  { part: "pending", label: "in attesa" },
  { part: "reserved", label: "in esecuzione" },
  { part: "delayed", label: "ritardati" },
];
const PAGE = 100;

const date = (s: number | null) => (s ? new Date(s * 1000).toLocaleString("it") : "");

/** Laravel queues stored in Redis (`queues:*` lists and zsets). */
export function LaravelQueuesView({ conn, db }: { conn: ConnectionConfig; db: number }) {
  const [queues, setQueues] = useState<LaravelQueue[] | null>(null);
  const [sel, setSel] = useState<{ q: LaravelQueue; part: QueuePart } | null>(null);
  const [page, setPage] = useState<{ total: number; jobs: QueueJob[] } | null>(null);
  const [offset, setOffset] = useState(0);
  const [detail, setDetail] = useState<QueueJob | null>(null);
  const [error, setError] = useState<string | null>(null);
  const heads = ["Job", "Tentativi", "Inserito", ...(sel && sel.part !== "pending" ? [sel.part === "reserved" ? "Scade" : "Disponibile da"] : []), "UUID"];
  const DEF: Record<string, number> = { Job: 260, Tentativi: 80, UUID: 300 };
  const tc = useTableColumns([...heads, "act"], [...heads.map((h) => DEF[h] ?? 160), 36], "laravel_jobs");

  const loadQueues = useCallback(() => {
    redisToolsApi.laravelQueues(conn.id, db).then(
      (q) => {
        setQueues(q);
        setError(null);
      },
      (e) => setError(errMsg(e)),
    );
  }, [conn.id, db]);
  useEffect(() => {
    loadQueues();
  }, [loadQueues]);

  const loadJobs = useCallback(() => {
    if (!sel) return;
    redisToolsApi.queueJobs(conn.id, db, sel.q.prefix, sel.q.name, sel.part, offset, PAGE).then(setPage, (e) => setError(errMsg(e)));
  }, [conn.id, db, sel, offset]);
  useEffect(() => {
    loadJobs();
  }, [loadJobs]);

  const del = async (j: QueueJob) => {
    const ok = await confirmDialog({
      title: `${conn.production ? "PRODUZIONE — " : ""}Eliminare il job dalla coda?`,
      body: `${j.job}${j.uuid ? ` (${j.uuid})` : ""}\nIl job non verrà eseguito.${conn.production ? `\n\n${prodNote(conn.name)}` : ""}`,
      confirmLabel: "Elimina",
      danger: true,
    });
    if (!ok || !sel) return;
    try {
      await redisToolsApi.queueJobDelete(conn.id, db, sel.q.prefix, sel.q.name, sel.part, j.payload);
      setDetail(null);
      loadJobs();
      loadQueues();
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const command = detail?.command ? phpUnserialize(detail.command) : null;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="font-semibold">Code Laravel in Redis (DB {db})</span>
        <button className="btn ml-auto px-2 py-1" onClick={() => (loadQueues(), loadJobs())} title="Aggiorna">
          <RefreshCw className="size-3.5" />
        </button>
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      {queues && !queues.length && (
        <p className="p-6 text-zinc-500">
          Nessuna coda Laravel in questo DB (chiavi <span className="font-mono">…queues:nome</span>). Se l'app usa la coda su database, guarda «Code e job falliti»
          nella connessione MySQL.
        </p>
      )}
      <div className="flex min-h-0 flex-1">
        {!!queues?.length && (
          <div className="w-72 shrink-0 overflow-auto border-r border-zinc-200 p-2 dark:border-zinc-800">
            {queues.map((q) => (
              <div key={q.prefix + q.name} className="mb-2 rounded-lg border border-zinc-200 bg-white p-2 dark:border-zinc-800 dark:bg-zinc-900">
                <div className="mb-1 font-mono text-sm font-semibold">{q.name}</div>
                <div className="mb-1 truncate font-mono text-[10px] text-zinc-500">{q.prefix}queues:…</div>
                <div className="grid grid-cols-3 gap-1">
                  {PARTS.map(({ part, label }) => {
                    const n = q[part];
                    const active = sel?.q === q && sel.part === part;
                    return (
                      <button
                        key={part}
                        className={`rounded px-1 py-1 text-center ${active ? "bg-sky-100 dark:bg-sky-950" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`}
                        onClick={() => {
                          setSel({ q, part });
                          setOffset(0);
                          setDetail(null);
                        }}
                      >
                        <div className={`font-mono text-base font-semibold ${part === "pending" && n > 1000 ? "text-amber-600" : ""}`}>{n.toLocaleString("it")}</div>
                        <div className="text-[10px] text-zinc-500">{label}</div>
                      </button>
                    );
                  })}
                </div>
              </div>
            ))}
          </div>
        )}
        {sel && page && (
          <div className="flex min-w-0 flex-1 flex-col">
            <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1 text-xs text-zinc-500 dark:border-zinc-800">
              <span>
                {sel.q.name} · {PARTS.find((p) => p.part === sel.part)?.label} · {page.total ? `${offset + 1}–${Math.min(offset + PAGE, page.total)} di ${page.total}` : "vuota"}
              </span>
              <button className="btn ml-auto px-2 py-0.5" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - PAGE))}>
                ‹
              </button>
              <button className="btn px-2 py-0.5" disabled={offset + PAGE >= page.total} onClick={() => setOffset(offset + PAGE)}>
                ›
              </button>
            </div>
            <div className={`min-h-0 overflow-auto ${detail ? "h-2/5 shrink-0" : "flex-1"}`}>
              <table ref={tc.tableRef} style={tc.tableStyle} className="rtable text-left text-xs">
                <colgroup>{tc.cols}</colgroup>
                <thead className="sticky top-0 bg-zinc-100 dark:bg-zinc-900">
                  <tr>
                    {heads.map((h, i) => (
                      <th key={h} className="px-2 py-1">
                        {h}
                        {tc.handle(i)}
                      </th>
                    ))}
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {page.jobs.map((j, i) => (
                    <tr
                      key={i}
                      className={`group cursor-pointer border-b border-zinc-100 dark:border-zinc-800 ${detail === j ? "bg-sky-50 dark:bg-sky-950" : "hover:bg-zinc-50 dark:hover:bg-zinc-900"}`}
                      onClick={() => setDetail(j)}
                    >
                      <td className="px-2 py-1 font-mono" title={j.job}>
                        {j.job.split("\\").pop()}
                      </td>
                      <td className="px-2 py-1 font-mono">{j.attempts ?? ""}</td>
                      <td className="px-2 py-1 whitespace-nowrap">{date(j.pushedAt)}</td>
                      {sel.part !== "pending" && <td className="px-2 py-1 whitespace-nowrap">{date(j.score)}</td>}
                      <td className="truncate px-2 py-1 font-mono text-zinc-500">{j.uuid}</td>
                      <td className="px-1 opacity-0 group-hover:opacity-100">
                        <button className="rounded p-1 text-red-600 hover:bg-red-100 dark:hover:bg-red-950" title="Elimina job" onClick={(e) => (e.stopPropagation(), del(j))}>
                          <Trash2 className="size-3" />
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            {detail && (
              <div className="grid min-h-0 flex-1 grid-cols-2 border-t border-zinc-200 dark:border-zinc-800">
                <div className="overflow-auto border-r border-zinc-200 p-3 dark:border-zinc-800">
                  {command ? <PhpTree value={command} /> : <p className="text-xs text-zinc-500">Nessun comando PHP serializzato nel payload.</p>}
                </div>
                <pre className="overflow-auto p-3 font-mono text-[11px] whitespace-pre-wrap select-text">{formatJson(detail.payload.text) ?? detail.payload.text}</pre>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
