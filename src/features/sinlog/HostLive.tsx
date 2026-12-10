import { Activity, Pause, Play } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { errMsg, sinlogApi, type ConnectionConfig, type LivePoint } from "../../lib/api";
import { useActive } from "../../lib/active";
import { fmtSize } from "../../lib/jobs";
import { LineChart } from "../../lib/LineChart";

const MAX_POINTS = 300;
const KEY = "host:live";

const rate = (v: number) => `${fmtSize(v)}/s`;
const pct = (v: number) => `${Math.round(v)}%`;

/** CPU, memory, network and disk every 2 seconds, from one SSH command that runs while the section is open. */
export function HostLive({ conn }: { conn: ConnectionConfig }) {
  const [open, setOpen] = useState(() => {
    try {
      return localStorage.getItem(KEY) === "1";
    } catch {
      return false;
    }
  });
  const [paused, setPaused] = useState(false);
  const [points, setPoints] = useState<LivePoint[]>([]);
  const [error, setError] = useState<string | null>(null);
  const active = useActive();
  const pausedRef = useRef(paused);
  pausedRef.current = paused;

  const toggle = () => {
    const v = !open;
    setOpen(v);
    try {
      if (v) localStorage.setItem(KEY, "1");
      else localStorage.removeItem(KEY);
    } catch {
      /* not remembered */
    }
  };

  useEffect(() => {
    if (!open || !active || paused) return;
    const streamId = `live-${conn.id}-${Math.random().toString(36).slice(2)}`;
    setError(null);
    sinlogApi
      .liveStart(conn.id, streamId, (p) => {
        if (pausedRef.current) return;
        setPoints((xs) => [...xs.slice(-(MAX_POINTS - 1)), p]);
      })
      .catch((e) => setError(errMsg(e)));
    return () => void sinlogApi.logsStop(streamId).catch(() => {});
  }, [open, active, paused, conn.id]);

  const s = (f: (p: LivePoint) => number) => points.map((p) => ({ t: p.t, v: f(p) }));
  return (
    <section className="mb-4">
      <div className="mb-1 flex items-center gap-2">
        <button className="flex items-center gap-1.5 font-semibold" onClick={toggle} aria-expanded={open}>
          <Activity className={`size-4 ${open && !paused ? "text-emerald-600" : "text-zinc-400"}`} /> Dal vivo
        </button>
        <span className="text-xs text-zinc-500">{open ? "un punto ogni 2 secondi, solo mentre la sezione è aperta" : "CPU, memoria, rete e disco ogni 2 secondi"}</span>
        <div className="flex-1" />
        {open && (
          <button className="btn px-2 py-1 text-xs" onClick={() => setPaused((p) => !p)}>
            {paused ? <Play className="size-3.5" /> : <Pause className="size-3.5" />} {paused ? "Riprendi" : "Pausa"}
          </button>
        )}
        <button className="btn px-2 py-1 text-xs" onClick={toggle}>
          {open ? "Chiudi" : "Apri"}
        </button>
      </div>
      {error && <p className="mb-2 rounded bg-red-50 p-2 text-xs text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      {open && (
        <div className="grid gap-2 lg:grid-cols-2">
          {points.length < 2 && !error && <p className="text-xs text-zinc-500">In attesa dei primi punti…</p>}
          {points.length >= 2 && (
            <>
              <LineChart title="CPU" points={s((p) => p.cpu)} format={pct} fixedMax={100} label="uso" second={{ label: "attesa disco", points: s((p) => p.iowait) }} />
              <LineChart title="Memoria usata" points={s((p) => p.memUsedPct)} format={pct} fixedMax={100} label="RAM" second={{ label: "swap", points: s((p) => p.swapUsedPct) }} />
              <LineChart title="Rete" points={s((p) => p.netRx)} format={rate} label="in" second={{ label: "out", points: s((p) => p.netTx) }} />
              <LineChart title="Disco" points={s((p) => p.diskRead)} format={rate} label="lettura" second={{ label: "scrittura", points: s((p) => p.diskWrite) }} />
            </>
          )}
        </div>
      )}
    </section>
  );
}
