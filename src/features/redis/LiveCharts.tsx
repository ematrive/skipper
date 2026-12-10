import { Pause, Play, Table2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { errMsg, redisApi, type ConnectionConfig } from "../../lib/api";
import { fmtBytes, parseInfo } from "./format";
import { useActive } from "../../lib/active";
import { hhmmss, LineChart } from "../../lib/LineChart";

interface Sample {
  t: number;
  ops: number;
  mem: number;
  maxmem: number;
  clients: number;
  hits: number;
  misses: number;
  inKbps: number;
  outKbps: number;
}

const MAX_POINTS = 300;

/** Live INFO metrics, polled only while this view is mounted. */
export function LiveCharts({ conn }: { conn: ConnectionConfig }) {
  const [samples, setSamples] = useState<Sample[]>([]);
  const [every, setEvery] = useState(2);
  const [paused, setPaused] = useState(false);
  const active = useActive();
  const [table, setTable] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (paused || !active) return;
    let alive = true;
    const poll = async () => {
      try {
        const info = await redisApi.info(conn.id);
        const m = Object.fromEntries(parseInfo(info).flatMap((s) => s.items));
        const n = (k: string) => Number(m[k] ?? 0);
        if (!alive) return;
        setSamples((s) =>
          [
            ...s,
            {
              t: Date.now(),
              ops: n("instantaneous_ops_per_sec"),
              mem: n("used_memory"),
              maxmem: n("maxmemory"),
              clients: n("connected_clients"),
              hits: n("keyspace_hits"),
              misses: n("keyspace_misses"),
              inKbps: n("instantaneous_input_kbps"),
              outKbps: n("instantaneous_output_kbps"),
            },
          ].slice(-MAX_POINTS),
        );
        setError(null);
      } catch (e) {
        if (alive) setError(errMsg(e));
      }
    };
    poll();
    const t = setInterval(poll, every * 1000);
    return () => {
      alive = false;
      clearInterval(t);
    };
  }, [conn.id, every, paused, active]);

  const series = useMemo(() => {
    const pick = (f: (s: Sample, i: number) => number | null) => samples.map((s, i) => ({ t: s.t, v: f(s, i) }));
    return {
      ops: pick((s) => s.ops),
      mem: pick((s) => s.mem),
      clients: pick((s) => s.clients),
      // Hit rate of the interval (deltas), null when there were no reads.
      hit: pick((s, i) => {
        const p = samples[i - 1];
        if (!p) return null;
        const h = s.hits - p.hits;
        const mi = s.misses - p.misses;
        return h + mi > 0 ? (h / (h + mi)) * 100 : null;
      }),
      inK: pick((s) => s.inKbps),
      outK: pick((s) => s.outKbps),
    };
  }, [samples]);

  const maxmem = samples[samples.length - 1]?.maxmem ?? 0;
  const num = (v: number) => (v >= 100 ? Math.round(v).toLocaleString("it") : v.toLocaleString("it", { maximumFractionDigits: 1 }));

  return (
    <div className="p-3">
      <div className="mb-3 flex items-center gap-2 text-xs text-zinc-500">
        <button className="btn px-2 py-1" onClick={() => setPaused(!paused)} title={paused ? "Riprendi" : "Pausa"}>
          {paused ? <Play className="size-3.5" /> : <Pause className="size-3.5" />}
        </button>
        <select className="field w-auto py-1 text-xs" value={every} onChange={(e) => setEvery(Number(e.target.value))}>
          {[1, 2, 5, 10].map((s) => (
            <option key={s} value={s}>
              ogni {s} s
            </option>
          ))}
        </select>
        <span>
          {samples.length} campioni (max {MAX_POINTS}) · si aggiorna solo con questa scheda aperta
        </span>
        <button className={`btn ml-auto px-2 py-1 text-xs ${table ? "border-sky-500" : ""}`} onClick={() => setTable(!table)}>
          <Table2 className="size-3.5" /> Tabella
        </button>
      </div>
      {error && <div className="mb-2 rounded bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      {!table ? (
        <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
          <LineChart title="Operazioni/s" points={series.ops} format={num} />
          <LineChart title="Memoria usata" points={series.mem} format={(v) => fmtBytes(v)} reference={maxmem ? { value: maxmem, label: `maxmemory ${fmtBytes(maxmem)}` } : undefined} />
          <LineChart title="Client connessi" points={series.clients} format={num} />
          <LineChart title="Hit rate (letture trovate)" points={series.hit} format={(v) => `${Math.round(v)}%`} fixedMax={100} />
          <LineChart title="Rete in entrata (KB/s)" points={series.inK} format={num} />
          <LineChart title="Rete in uscita (KB/s)" points={series.outK} format={num} />
        </div>
      ) : (
        <table className="w-full text-right font-mono text-xs">
          <thead className="font-sans text-zinc-500">
            <tr>
              {["ora", "ops/s", "memoria", "client", "hit rate", "in KB/s", "out KB/s"].map((h) => (
                <th key={h} className="px-2 py-1 font-normal">
                  {h}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {samples
              .map((s, i) => ({ s, hit: series.hit[i]?.v }))
              .slice(-60)
              .reverse()
              .map(({ s, hit }) => (
                <tr key={s.t} className="border-t border-zinc-100 dark:border-zinc-800">
                  <td className="px-2 py-0.5">{hhmmss(s.t)}</td>
                  <td className="px-2">{num(s.ops)}</td>
                  <td className="px-2">{fmtBytes(s.mem)}</td>
                  <td className="px-2">{s.clients}</td>
                  <td className="px-2">{hit != null ? `${Math.round(hit)}%` : "—"}</td>
                  <td className="px-2">{num(s.inKbps)}</td>
                  <td className="px-2">{num(s.outKbps)}</td>
                </tr>
              ))}
          </tbody>
        </table>
      )}
    </div>
  );
}
