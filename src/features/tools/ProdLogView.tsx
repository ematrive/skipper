import { invoke } from "@tauri-apps/api/core";
import { RefreshCw, Search, Trash2, TriangleAlert, Undo2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { serverPrefix, errMsg, type ConnectionConfig } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { HelpButton } from "../help/HelpButton";
import { notify } from "../../lib/notify";

interface Entry {
  id: number;
  at: string;
  connId: string;
  connName: string;
  action: string;
  detail: string;
  error: string | null;
  /** Copies of the rows before the change (undoable). */
  snapshots: number;
}

interface SnapshotRow {
  id: number;
  connId: string;
  snapshot: { schema: string; table: string; columns: string[]; pk: string[]; rows: (string | null)[][] };
  restoredAt: string | null;
}

/** «Annulla questa modifica»: the rows saved before the change, put back after a confirmation with the SQL. */
async function undo(logId: number, connName: string): Promise<string> {
  const snaps = await invoke<SnapshotRow[]>("prod_snapshots", { logId });
  const todo = snaps.filter((s) => !s.restoredAt);
  if (!todo.length) return "Le righe sono già state ripristinate.";
  let done = 0;
  for (const s of todo) {
    const preview = await invoke<string[]>("snapshot_restore_preview", { snapshotId: s.id });
    if (!preview.length) continue;
    const shown = preview.slice(0, 30).join("\n") + (preview.length > 30 ? `\n… e altre ${preview.length - 30} istruzioni` : "");
    const ok = await confirmDialog({
      title: `Riportare ${s.snapshot.rows.length} righe di ${s.snapshot.table} come prima?`,
      body: `Su ${connName}, in una transazione. Le righe ancora presenti tornano ai valori di prima (UPDATE), quelle eliminate vengono reinserite (INSERT). Eventuali modifiche fatte dopo su queste righe vengono sovrascritte.\n\n${shown}`,
      confirmLabel: "Ripristina le righe",
      danger: true,
    });
    if (!ok) break;
    await invoke("snapshot_restore", { snapshotId: s.id });
    done += 1;
  }
  return done ? `Righe ripristinate (${done} ${done === 1 ? "tabella" : "tabelle"}).` : "";
}

const when = (iso: string) => new Date(iso).toLocaleString("it", { day: "2-digit", month: "2-digit", year: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit" });

/** What was changed on production connections from this computer (newest first). */
export function ProdLogView({ connections }: { connections: ConnectionConfig[] }) {
  const [entries, setEntries] = useState<Entry[]>([]);
  const [conn, setConn] = useState("");
  const [q, setQ] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  const runUndo = async (e: Entry) => {
    setError(null);
    try {
      const msg = await undo(e.id, e.connName);
      if (msg) notify(msg);
      load();
    } catch (err) {
      notify(errMsg(err), "err");
    }
  };
  const load = useCallback(() => {
    invoke<Entry[]>("prod_log_list", { connId: conn || null, search: q, limit: 1000 }).then(setEntries, (e) => setError(errMsg(e)));
  }, [conn, q]);
  // Mounted only while shown (see App): loads on open and while filtering.
  useEffect(() => {
    const t = window.setTimeout(load, 200);
    return () => window.clearTimeout(t);
  }, [load]);
  const prod = connections.filter((c) => c.production);
  const clear = async () => {
    const ok = await confirmDialog({ title: "Svuotare il registro?", body: "Vengono cancellate tutte le voci del registro di questo computer.", confirmLabel: "Svuota", danger: true });
    if (!ok) return;
    await invoke("prod_log_clear").catch((e) => notify(errMsg(e), "err"));
    load();
  };
  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="flex flex-wrap items-center gap-3 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <h1 className="font-semibold">Registro produzione</h1>
        <span className="text-xs text-zinc-500">modifiche fatte da questo computer sulle connessioni di produzione, ultimi 180 giorni</span>
        <div className="flex-1" />
        <select className="field w-auto py-1 text-xs" value={conn} onChange={(e) => setConn(e.target.value)}>
          <option value="">tutte le connessioni</option>
          {prod.map((c) => (
            <option key={c.id} value={c.id}>
              {serverPrefix(c)}
              {c.name}
            </option>
          ))}
        </select>
        <div className="relative w-56">
          <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
          <input className="field py-1 pl-7 text-xs" placeholder="cerca (tabella, file, comando…)" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>
        <button className="btn px-2 py-1" onClick={load} title="Aggiorna">
          <RefreshCw className="size-3.5" />
        </button>
        <button className="btn btn-danger px-2 py-1 text-xs" onClick={clear} disabled={!entries.length}>
          <Trash2 className="size-3.5" /> Svuota
        </button>
        <HelpButton topic="sicurezza#registro-produzione" />
      </header>
      {error && <div className="bg-red-50 px-4 py-2 text-sm text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      <div className="min-h-0 flex-1 overflow-auto">
        {!entries.length ? (
          <p className="p-4 text-sm text-zinc-500">
            {q || conn ? "Nessuna voce trovata." : "Ancora nessuna modifica in produzione registrata su questo computer."}
          </p>
        ) : (
          <table className="w-full table-fixed text-left text-xs">
            <thead className="sticky top-0 bg-zinc-100 text-zinc-500 dark:bg-zinc-900">
              <tr>
                <th className="w-36 px-3 py-1.5 font-medium">Quando</th>
                <th className="w-48 px-2 py-1.5 font-medium">Connessione</th>
                <th className="w-44 px-2 py-1.5 font-medium">Azione</th>
                <th className="px-2 py-1.5 font-medium">Dettaglio</th>
              </tr>
            </thead>
            <tbody>
              {entries.map((e) => (
                <tr
                  key={e.id}
                  className="cursor-pointer border-b border-zinc-100 align-top hover:bg-zinc-50 dark:border-zinc-800 dark:hover:bg-zinc-900"
                  onClick={() => setOpen(open === e.id ? null : e.id)}
                >
                  <td className="px-3 py-1.5 whitespace-nowrap text-zinc-500 tabular-nums">{when(e.at)}</td>
                  <td className="truncate px-2 py-1.5" title={e.connName}>
                    {e.connName}
                  </td>
                  <td className="px-2 py-1.5">
                    {e.action}
                    {e.snapshots > 0 && !e.error && (
                      <span className="ml-1 inline-flex items-center gap-0.5 text-sky-700 dark:text-sky-400" title="Le righe di prima sono salvate: si può annullare">
                        <Undo2 className="size-3" />
                      </span>
                    )}
                    {e.error && (
                      <span className="ml-1 inline-flex items-center gap-0.5 text-red-700 dark:text-red-400" title={e.error}>
                        <TriangleAlert className="size-3" /> errore
                      </span>
                    )}
                  </td>
                  <td className={`px-2 py-1.5 font-mono select-text ${open === e.id ? "whitespace-pre-wrap break-all" : "truncate"}`} title={open === e.id ? undefined : e.detail}>
                    {e.detail}
                    {open === e.id && e.error && <div className="mt-1 text-red-700 dark:text-red-400">{e.error}</div>}
                    {open === e.id && e.snapshots > 0 && (
                      <div className="mt-1.5 font-sans">
                        <button
                          className="btn px-2 py-0.5 text-xs"
                          onClick={(ev) => {
                            ev.stopPropagation();
                            void runUndo(e);
                          }}
                        >
                          <Undo2 className="size-3.5" /> Annulla questa modifica…
                        </button>
                        <span className="ml-2 text-zinc-500">le righe di prima restano 30 giorni</span>
                      </div>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </div>
  );
}
