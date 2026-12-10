import { Eraser, Pause, Play, Search, Square } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { errMsg, redisApi, type ConnectionConfig } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { prodNote } from "../../lib/prodConfirm";

const MAX_LINES = 5000;

export function Monitor({ conn }: { conn: ConnectionConfig }) {
  const [lines, setLines] = useState<string[]>([]);
  const [running, setRunning] = useState(false);
  const [paused, setPaused] = useState(false);
  const [filter, setFilter] = useState("");
  const [error, setError] = useState<string | null>(null);
  const monitorId = useRef<string | null>(null);
  const pausedRef = useRef(false);
  pausedRef.current = paused;
  const bottom = useRef<HTMLDivElement>(null);

  const stop = () => {
    if (monitorId.current) redisApi.monitorStop(conn.id, monitorId.current).catch(() => {});
    monitorId.current = null;
    setRunning(false);
  };

  // Stop the server-side task when leaving the workspace.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => stop, [conn.id]);

  const start = async () => {
    const ok = await confirmDialog({
      title: `${conn.production ? "PRODUZIONE — " : ""}Avviare MONITOR?`,
      body:
        "MONITOR mostra ogni comando eseguito sul server. Su un'istanza molto attiva riduce le prestazioni di Redis (anche del 50%)." +
        (conn.production ? " Usalo per poco tempo." : "") +
        "\n\nSi ferma da solo dopo 10 minuti." +
        (conn.production ? `\n\n${prodNote(conn.name)}` : ""),
      confirmLabel: "Avvia",
      danger: conn.production,
    });
    if (!ok) return;
    const id = crypto.randomUUID();
    monitorId.current = id;
    setError(null);
    try {
      await redisApi.monitorStart(conn.id, id, (batch) => {
        if (monitorId.current !== id) return;
        if (batch.some((l) => l.startsWith("[monitor]") && !l.includes("scartate"))) setRunning(false);
        if (pausedRef.current) return;
        setLines((ls) => {
          const next = ls.concat(batch);
          return next.length > MAX_LINES ? next.slice(next.length - MAX_LINES) : next;
        });
      });
      setRunning(true);
    } catch (e) {
      monitorId.current = null;
      setError(errMsg(e));
    }
  };

  const shown = useMemo(() => {
    const f = filter.toLowerCase();
    return f ? lines.filter((l) => l.toLowerCase().includes(f)) : lines;
  }, [lines, filter]);

  useEffect(() => {
    if (!paused) bottom.current?.scrollIntoView({ block: "end" });
  }, [shown, paused]);

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        {running ? (
          <button className="btn btn-danger px-2 py-1" onClick={stop}>
            <Square className="size-3.5" /> Ferma
          </button>
        ) : (
          <button className="btn btn-primary px-2 py-1" onClick={start}>
            <Play className="size-3.5" /> Avvia MONITOR
          </button>
        )}
        <button className="btn px-2 py-1" onClick={() => setPaused(!paused)} disabled={!running} title="Sospendi la visualizzazione">
          {paused ? <Play className="size-3.5" /> : <Pause className="size-3.5" />}
        </button>
        <button className="btn px-2 py-1" onClick={() => setLines([])} title="Pulisci">
          <Eraser className="size-3.5" />
        </button>
        <div className="relative w-72">
          <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
          <input className="field py-1 pl-7" placeholder="filtra (es. HGET, laravel:)" value={filter} onChange={(e) => setFilter(e.target.value)} />
        </div>
        <span className="ml-auto text-xs text-zinc-500">
          {running && <span className="mr-2 inline-block size-2 animate-pulse rounded-full bg-red-500" />}
          {shown.length} / {lines.length} righe (max {MAX_LINES})
        </span>
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      <div className="min-h-0 flex-1 overflow-auto bg-white p-2 font-mono text-[11px] leading-4 select-text dark:bg-zinc-950">
        {shown.map((l, i) => (
          <div key={i} className={`whitespace-pre-wrap break-all ${l.startsWith("[monitor]") ? "text-amber-600" : ""}`}>
            {l}
          </div>
        ))}
        <div ref={bottom} />
      </div>
    </div>
  );
}
