import { Clock, Play, Star, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { errMsg, toolsApi, type HistoryEntry, type SavedQuery } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { usePaneSize } from "../../lib/colwidths";

/** Side panel of the SQL editor: history of executed queries and saved queries. */
export function QueryLibrary({
  connId,
  version,
  onInsert,
  onRun,
  onClose,
}: {
  connId: string;
  /** Bumped after each run/save to refresh. */
  version: number;
  onInsert: (sql: string) => void;
  onRun: (sql: string) => void;
  onClose: () => void;
}) {
  const [tab, setTab] = useState<"history" | "saved">("history");
  const pane = usePaneSize("queryLibrary", { def: 320, min: 220, max: 900, edge: "start" });
  const [q, setQ] = useState("");
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [saved, setSaved] = useState<SavedQuery[]>([]);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      if (tab === "history") setHistory(await toolsApi.historyList(connId, q));
      else setSaved(await toolsApi.savedList(connId));
      setError(null);
    } catch (e) {
      setError(errMsg(e));
    }
  }, [connId, q, tab]);

  useEffect(() => {
    load();
  }, [load, version]);

  const shownSaved = saved.filter((s) => !q || `${s.name} ${s.sql}`.toLowerCase().includes(q.toLowerCase()));

  return (
    <div className="relative flex h-full shrink-0 flex-col border-l border-zinc-200 bg-zinc-50 dark:border-zinc-800 dark:bg-zinc-900/50" style={{ width: pane.size }}>
      {pane.handle}
      <div className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1.5 text-xs dark:border-zinc-800">
        {(
          [
            ["history", Clock, "Cronologia"],
            ["saved", Star, "Salvate"],
          ] as const
        ).map(([id, Icon, label]) => (
          <button key={id} className={`flex items-center gap-1 rounded px-2 py-0.5 ${tab === id ? "bg-zinc-200 font-semibold dark:bg-zinc-800" : "text-zinc-500"}`} onClick={() => setTab(id)}>
            <Icon className="size-3.5" /> {label}
          </button>
        ))}
        <div className="flex-1" />
        <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={onClose} title="Chiudi">
          <X className="size-3.5" />
        </button>
      </div>
      <div className="flex gap-1 p-2">
        <input className="field py-1 text-xs" placeholder="cerca" value={q} onChange={(e) => setQ(e.target.value)} />
        {tab === "history" && history.length > 0 && (
          <button
            className="btn shrink-0 px-2 py-1 text-xs"
            title="Svuota cronologia di questa connessione"
            onClick={async () => {
              if (await confirmDialog({ title: "Svuotare la cronologia?", body: "Vengono eliminate le query eseguite su questa connessione.", confirmLabel: "Svuota", danger: true })) {
                await toolsApi.historyClear(connId);
                load();
              }
            }}
          >
            <Trash2 className="size-3.5" />
          </button>
        )}
      </div>
      {error && <p className="px-2 text-xs text-red-600">{error}</p>}
      <div className="min-h-0 flex-1 overflow-auto px-2 pb-2">
        {tab === "history" &&
          history.map((h) => (
            <div
              key={h.id}
              className="group mb-1 cursor-pointer rounded border border-zinc-200 bg-white p-1.5 hover:border-sky-400 dark:border-zinc-800 dark:bg-zinc-950"
              onClick={() => onInsert(h.sql)}
              onDoubleClick={() => onRun(h.sql)}
              title="Clic: inserisci · doppio clic: esegui"
            >
              <pre className="line-clamp-3 font-mono text-[11px] whitespace-pre-wrap">{h.sql}</pre>
              <div className="mt-0.5 flex gap-2 text-[10px] text-zinc-500">
                <span>{new Date(h.ranAt.replace(" ", "T") + "Z").toLocaleString("it")}</span>
                <span>{h.elapsedMs} ms</span>
                {h.error ? <span className="truncate text-red-600" title={h.error}>errore</span> : <span>{h.rows} righe</span>}
              </div>
            </div>
          ))}
        {tab === "history" && !history.length && <p className="p-4 text-center text-xs text-zinc-500">Nessuna query eseguita.</p>}
        {tab === "saved" &&
          shownSaved.map((s) => (
            <div
              key={s.id}
              className="group mb-1 cursor-pointer rounded border border-zinc-200 bg-white p-1.5 hover:border-sky-400 dark:border-zinc-800 dark:bg-zinc-950"
              onClick={() => onInsert(s.sql)}
              onDoubleClick={() => onRun(s.sql)}
            >
              <div className="flex items-center gap-1 text-xs font-semibold">
                <span className="truncate">{s.name}</span>
                {!s.connId && <span className="rounded bg-zinc-200 px-1 text-[9px] font-normal dark:bg-zinc-800">tutte</span>}
                <button className="ml-auto rounded p-0.5 opacity-0 group-hover:opacity-100 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Esegui" onClick={(e) => (e.stopPropagation(), onRun(s.sql))}>
                  <Play className="size-3" />
                </button>
                <button
                  className="rounded p-0.5 text-red-600 opacity-0 group-hover:opacity-100 hover:bg-red-100 dark:hover:bg-red-950"
                  title="Elimina"
                  onClick={async (e) => {
                    e.stopPropagation();
                    if (await confirmDialog({ title: `Eliminare «${s.name}»?`, body: s.sql.slice(0, 300), confirmLabel: "Elimina", danger: true })) {
                      await toolsApi.savedDelete(s.id);
                      load();
                    }
                  }}
                >
                  <Trash2 className="size-3" />
                </button>
              </div>
              <pre className="line-clamp-2 font-mono text-[11px] whitespace-pre-wrap text-zinc-600 dark:text-zinc-400">{s.sql}</pre>
            </div>
          ))}
        {tab === "saved" && !shownSaved.length && <p className="p-4 text-center text-xs text-zinc-500">Nessuna query salvata. Usa ⌘S nell'editor.</p>}
      </div>
    </div>
  );
}
