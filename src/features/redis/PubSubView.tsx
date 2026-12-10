import { Eraser, Pause, Play, RefreshCw, Search, Send, Square } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { errMsg, redisApi, redisToolsApi, type ConnectionConfig, type PubMsg } from "../../lib/api";
import { confirmProd } from "../../lib/prodConfirm";
import { formatJson } from "../../lib/json";
import { usePaneSize } from "../../lib/colwidths";

const MAX = 5000;

/** Subscribe to channels/patterns on a dedicated connection; publish messages. */
export function PubSubView({ conn }: { conn: ConnectionConfig }) {
  const [subs, setSubs] = useState("");
  const pane = usePaneSize("redisChannels", { def: 256, min: 180, max: 640 });
  const [running, setRunning] = useState<string | null>(null);
  const [msgs, setMsgs] = useState<PubMsg[]>([]);
  const [paused, setPaused] = useState(false);
  const [filter, setFilter] = useState("");
  const [channels, setChannels] = useState<[string, number][] | null>(null);
  const [pubChannel, setPubChannel] = useState("");
  const [pubText, setPubText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [sel, setSel] = useState<PubMsg | null>(null);
  const [delivered, setDelivered] = useState<number | null>(null);
  const pausedRef = useRef(false);
  pausedRef.current = paused;
  const runRef = useRef<string | null>(null);

  useEffect(
    () => () => {
      if (runRef.current) redisToolsApi.stop(runRef.current);
    },
    [],
  );

  const loadChannels = () => redisToolsApi.pubsubChannels(conn.id, "*").then(setChannels, (e) => setError(errMsg(e)));
  useEffect(() => {
    loadChannels();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [conn.id]);

  const start = async (list = subs) => {
    const items = list.split(/[\s,]+/).filter(Boolean);
    if (!items.length) return;
    const patterns = items.filter((s) => /[*?[]/.test(s));
    const plain = items.filter((s) => !/[*?[]/.test(s));
    if (runRef.current) await redisToolsApi.stop(runRef.current);
    const id = crypto.randomUUID();
    runRef.current = id;
    setRunning(id);
    setError(null);
    try {
      await redisToolsApi.pubsubStart(conn.id, id, plain, patterns, (batch) => {
        if (runRef.current !== id || pausedRef.current) return;
        setMsgs((m) => {
          const next = m.concat(batch);
          return next.length > MAX ? next.slice(next.length - MAX) : next;
        });
      });
    } catch (e) {
      setError(errMsg(e));
      setRunning(null);
      runRef.current = null;
    }
  };

  const stop = () => {
    if (runRef.current) redisToolsApi.stop(runRef.current);
    runRef.current = null;
    setRunning(null);
  };

  const publish = async () => {
    if (!pubChannel.trim()) return;
    if (conn.production) {
      const ok = await confirmProd({
        action: `Pubblicare su ${pubChannel}`,
        target: conn.name,
        detail: `I sottoscrittori reali (app, worker) riceveranno il messaggio:\n\n${pubText.slice(0, 400)}`,
        button: "Pubblica",
      });
      if (!ok) return;
    }
    try {
      const r = await redisApi.exec(conn.id, conn.redisDb ?? 0, ["PUBLISH", pubChannel.trim(), pubText]);
      if (r.t === "err") setError(r.v);
      else {
        setError(null);
        setDelivered(r.t === "int" ? r.v : null);
      }
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const shown = useMemo(() => {
    const f = filter.toLowerCase();
    return f ? msgs.filter((m) => m.channel.toLowerCase().includes(f) || m.payload.text.toLowerCase().includes(f)) : msgs;
  }, [msgs, filter]);

  return (
    <div className="flex h-full min-h-0">
      <div className="relative flex shrink-0 flex-col border-r border-zinc-200 dark:border-zinc-800" style={{ width: pane.size }}>
        {pane.handle}
        <div className="flex items-center gap-2 border-b border-zinc-200 px-2 py-1.5 text-xs font-semibold dark:border-zinc-800">
          Canali attivi
          <button className="ml-auto rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={loadChannels} title="Aggiorna">
            <RefreshCw className="size-3.5" />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-auto p-1 text-xs">
          {channels?.map(([c, n]) => (
            <button
              key={c}
              className="flex w-full items-center gap-1 rounded px-1.5 py-0.5 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
              onClick={() => {
                setSubs(c);
                setPubChannel(c);
              }}
              title="Usa questo canale"
            >
              <span className="min-w-0 flex-1 truncate font-mono">{c}</span>
              <span className="text-zinc-500">{n}</span>
            </button>
          ))}
          {channels && !channels.length && <p className="p-2 text-zinc-500">Nessun canale con iscritti.</p>}
        </div>
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
          <input
            className="field w-80 py-1 font-mono text-xs"
            placeholder="canali o pattern, es. events notifications:*"
            value={subs}
            onChange={(e) => setSubs(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && start()}
          />
          {running ? (
            <button className="btn btn-danger px-2 py-1 text-xs" onClick={stop}>
              <Square className="size-3.5" /> Stop
            </button>
          ) : (
            <button className="btn btn-primary px-2 py-1 text-xs" onClick={() => start()} disabled={!subs.trim()}>
              <Play className="size-3.5" /> Iscriviti
            </button>
          )}
          <button className="btn px-2 py-1" onClick={() => setPaused(!paused)} disabled={!running} title="Sospendi la visualizzazione">
            {paused ? <Play className="size-3.5" /> : <Pause className="size-3.5" />}
          </button>
          <button className="btn px-2 py-1" onClick={() => setMsgs([])} title="Pulisci">
            <Eraser className="size-3.5" />
          </button>
          <div className="relative w-56">
            <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
            <input className="field py-1 pl-7 text-xs" placeholder="filtra" value={filter} onChange={(e) => setFilter(e.target.value)} />
          </div>
          <span className="ml-auto text-xs text-zinc-500">
            {running && <span className="mr-1 inline-block size-2 animate-pulse rounded-full bg-emerald-500" />}
            {shown.length} / {msgs.length} messaggi
          </span>
        </div>
        {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
        <div className={`min-h-0 overflow-auto font-mono text-[11px] ${sel ? "h-1/2 shrink-0" : "flex-1"}`}>
          {shown.map((m, i) => (
            <div
              key={i}
              className={`flex cursor-pointer gap-2 border-b border-zinc-100 px-3 py-0.5 dark:border-zinc-800 ${sel === m ? "bg-sky-50 dark:bg-sky-950" : "hover:bg-zinc-50 dark:hover:bg-zinc-900"}`}
              onClick={() => setSel(m)}
            >
              <span className="shrink-0 text-zinc-400">{new Date(m.atMs).toLocaleTimeString("it")}</span>
              <span className={`shrink-0 ${m.channel === "[errore]" ? "text-red-600" : "text-sky-700 dark:text-sky-400"}`}>{m.channel}</span>
              <span className="truncate">{m.payload.text}</span>
            </div>
          ))}
          {!msgs.length && <p className="p-4 font-sans text-xs text-zinc-500">Iscriviti a uno o più canali (i pattern con * usano PSUBSCRIBE). I messaggi arrivano su una connessione dedicata; si ferma da sola dopo un'ora.</p>}
        </div>
        {sel && (
          <pre className="min-h-0 flex-1 overflow-auto border-t border-zinc-200 p-3 font-mono text-xs whitespace-pre-wrap select-text dark:border-zinc-800">
            {formatJson(sel.payload.text) ?? sel.payload.text}
          </pre>
        )}
        <div className="flex items-center gap-2 border-t border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
          <input className="field w-56 py-1 font-mono text-xs" placeholder="canale" value={pubChannel} onChange={(e) => setPubChannel(e.target.value)} />
          <input
            className="field flex-1 py-1 font-mono text-xs"
            placeholder="messaggio"
            value={pubText}
            onChange={(e) => setPubText(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && publish()}
          />
          <button className="btn px-2 py-1 text-xs" onClick={publish} disabled={!pubChannel.trim()}>
            <Send className="size-3.5" /> Pubblica
          </button>
          {delivered != null && <span className="text-xs text-zinc-500">ricevuto da {delivered} iscritti</span>}
        </div>
      </div>
    </div>
  );
}
