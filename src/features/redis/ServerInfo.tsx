import { RefreshCw, Search } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { errMsg, redisApi, type ConnectionConfig, type Reply } from "../../lib/api";
import { fmtReply, parseInfo } from "./format";
import { LiveCharts } from "./LiveCharts";
import { useTableColumns } from "../../lib/colwidths";
import { useActive } from "../../lib/active";
import { LIMITS, above } from "../../lib/thresholds";

type Sub = "info" | "charts" | "slowlog" | "clients";

export function ServerInfo({ conn }: { conn: ConnectionConfig }) {
  const [sub, setSub] = useState<Sub>("info");
  const [info, setInfo] = useState<string | null>(null);
  const [slow, setSlow] = useState<Reply | null>(null);
  const [clients, setClients] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [auto, setAuto] = useState(false);
  const active = useActive();

  const refresh = useCallback(async () => {
    try {
      if (sub === "info") setInfo(await redisApi.info(conn.id));
      if (sub === "slowlog") setSlow(await redisApi.exec(conn.id, conn.redisDb ?? 0, ["SLOWLOG", "GET", "100"]));
      if (sub === "clients") {
        const r = await redisApi.exec(conn.id, conn.redisDb ?? 0, ["CLIENT", "LIST"]);
        setClients(r.t === "str" ? r.v.text : fmtReply(r));
      }
      setError(null);
    } catch (e) {
      setError(errMsg(e));
    }
  }, [conn.id, conn.redisDb, sub]);

  useEffect(() => void refresh(), [refresh]);
  useEffect(() => {
    if (!auto || !active) return;
    const t = setInterval(refresh, 5000);
    return () => clearInterval(t);
  }, [auto, active, refresh]);

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        {(["info", "charts", "slowlog", "clients"] as Sub[]).map((s) => (
          <button key={s} className={`rounded px-2 py-0.5 ${sub === s ? "bg-zinc-200 dark:bg-zinc-800" : "text-zinc-500"}`} onClick={() => setSub(s)}>
            {s === "info" ? "Panoramica" : s === "charts" ? "Grafici" : s === "slowlog" ? "Slowlog" : "Client connessi"}
          </button>
        ))}
        <div className="flex-1" />
        {sub !== "charts" && (
          <>
            <label className="flex items-center gap-1 text-xs text-zinc-500">
              <input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} /> aggiorna ogni 5 s
            </label>
            <button className="btn px-2 py-1" onClick={refresh}>
              <RefreshCw className="size-3.5" />
            </button>
          </>
        )}
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      <div className="min-h-0 flex-1 overflow-auto">
        {sub === "charts" && <LiveCharts conn={conn} />}
        {sub === "info" && info && <InfoPanel info={info} filter={filter} setFilter={setFilter} />}
        {sub === "slowlog" && slow && <SlowlogPanel reply={slow} />}
        {sub === "clients" && clients != null && <ClientsPanel text={clients} />}
      </div>
    </div>
  );
}

function Stat({ label, value, warn }: { label: string; value: string; warn?: boolean }) {
  return (
    <div className="rounded-lg border border-zinc-200 bg-white px-3 py-2 dark:border-zinc-800 dark:bg-zinc-900">
      <div className="text-[11px] text-zinc-500">{label}</div>
      <div className={`font-mono text-base font-semibold ${warn ? "text-red-600" : ""}`}>{value}</div>
    </div>
  );
}

function InfoPanel({ info, filter, setFilter }: { info: string; filter: string; setFilter: (s: string) => void }) {
  const sections = useMemo(() => parseInfo(info), [info]);
  const m = useMemo(() => Object.fromEntries(sections.flatMap((s) => s.items)), [sections]);
  const n = (k: string) => Number(m[k] ?? 0);
  const hits = n("keyspace_hits");
  const misses = n("keyspace_misses");
  const hitRate = hits + misses ? `${((hits / (hits + misses)) * 100).toFixed(1)}%` : "—";
  const uptime = n("uptime_in_seconds");
  const days = Math.floor(uptime / 86400);
  const maxmem = n("maxmemory");
  const memPct = maxmem ? (n("used_memory") / maxmem) * 100 : null;
  const f = filter.toLowerCase();

  return (
    <div className="p-3">
      <div className="mb-4 grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-2">
        <Stat label="Versione" value={m.redis_version ?? "?"} />
        <Stat label="Uptime" value={days ? `${days} g` : `${Math.floor(uptime / 3600)} h`} />
        <Stat label="Memoria usata" value={m.used_memory_human ?? "?"} />
        <Stat label="Max memory" value={maxmem ? `${m.maxmemory_human} (${memPct!.toFixed(0)}%)` : "illimitata"} warn={memPct != null && !!above(memPct, LIMITS.redisMemPct)} />
        <Stat label="Picco memoria" value={m.used_memory_peak_human ?? "?"} />
        <Stat label="Frammentazione" value={m.mem_fragmentation_ratio ?? "?"} warn={n("mem_fragmentation_ratio") > 1.5} />
        <Stat label="Client connessi" value={m.connected_clients ?? "?"} />
        <Stat label="Client bloccati" value={m.blocked_clients ?? "0"} warn={n("blocked_clients") > 0} />
        <Stat label="Operazioni/s" value={m.instantaneous_ops_per_sec ?? "?"} />
        <Stat label="Hit rate" value={hitRate} />
        <Stat label="Chiavi espulse" value={m.evicted_keys ?? "0"} warn={n("evicted_keys") > 0} />
        <Stat label="Ultimo salvataggio RDB" value={m.rdb_last_bgsave_status ?? "?"} warn={m.rdb_last_bgsave_status === "err"} />
        <Stat label="Ruolo" value={`${m.role ?? "?"}${m.connected_slaves && m.connected_slaves !== "0" ? ` (${m.connected_slaves} repliche)` : ""}`} />
      </div>
      <div className="relative mb-2 w-72">
        <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
        <input className="field py-1 pl-7" placeholder="filtra parametri" value={filter} onChange={(e) => setFilter(e.target.value)} />
      </div>
      <div className="columns-1 gap-4 xl:columns-2">
        {sections.map((s) => {
          const items = s.items.filter(([k, v]) => !f || k.toLowerCase().includes(f) || v.toLowerCase().includes(f));
          if (!items.length) return null;
          return (
            <div key={s.section} className="mb-4 break-inside-avoid">
              <h3 className="mb-1 font-semibold">{s.section}</h3>
              <table className="w-full text-xs">
                <tbody>
                  {items.map(([k, v]) => (
                    <tr key={k} className="border-b border-zinc-100 dark:border-zinc-800">
                      <td className="w-1/2 py-0.5 pr-2 text-zinc-500">{k}</td>
                      <td className="py-0.5 font-mono break-all select-text">{v}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          );
        })}
      </div>
    </div>
  );
}

const SLOW_HEADS: [string, number, boolean][] = [
  ["ID", 70, false],
  ["Quando", 170, false],
  ["Durata", 90, true],
  ["Comando", 520, false],
  ["Client", 220, false],
];

function SlowlogPanel({ reply }: { reply: Reply }) {
  const tc = useTableColumns(
    SLOW_HEADS.map((h) => h[0]),
    SLOW_HEADS.map((h) => h[1]),
    "redis_slowlog",
  );
  if (reply.t !== "arr") return <pre className="p-3 text-xs">{fmtReply(reply)}</pre>;
  if (!reply.v.length) return <p className="p-4 text-zinc-500">Slowlog vuoto.</p>;
  const str = (r: Reply | undefined): string => (r ? (r.t === "str" ? r.v.text : r.t === "int" ? String(r.v) : r.t === "arr" ? r.v.map(str).join(" ") : fmtReply(r)) : "");
  return (
    <table ref={tc.tableRef} style={tc.tableStyle} className="rtable text-left text-xs">
      <colgroup>{tc.cols}</colgroup>
      <thead className="sticky top-0 bg-zinc-100 dark:bg-zinc-900">
        <tr>
          {SLOW_HEADS.map(([h, , right], i) => (
            <th key={h} className={`px-2 py-1 ${right ? "text-right" : ""}`}>
              {h}
              {tc.handle(i)}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {reply.v.map((e, i) => {
          if (e.t !== "arr") return null;
          const [id, ts, us, args, addr, name] = e.v;
          return (
            <tr key={i} className="border-b border-zinc-100 dark:border-zinc-800">
              <td className="px-2 py-1 font-mono">{str(id)}</td>
              <td className="px-2 py-1 whitespace-nowrap">{new Date(Number(str(ts)) * 1000).toLocaleString()}</td>
              <td className="px-2 py-1 text-right font-mono">{(Number(str(us)) / 1000).toFixed(1)} ms</td>
              <td className="px-2 py-1 font-mono select-text" title={str(args)}>
                {str(args)}
              </td>
              <td className="px-2 py-1 font-mono">
                {str(addr)} {str(name)}
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

function ClientsPanel({ text }: { text: string }) {
  const cols = ["id", "addr", "name", "age", "idle", "db", "cmd", "flags", "tot-mem", "lib-name"];
  const tc = useTableColumns(cols, [70, 170, 140, 70, 70, 50, 120, 70, 90, 120], "redis_clients");
  const rows = text
    .split("\n")
    .filter(Boolean)
    .map((l) => Object.fromEntries(l.trim().split(" ").map((kv) => [kv.slice(0, kv.indexOf("=")), kv.slice(kv.indexOf("=") + 1)])));
  return (
    <table ref={tc.tableRef} style={tc.tableStyle} className="rtable text-left text-xs">
      <colgroup>{tc.cols}</colgroup>
      <thead className="sticky top-0 bg-zinc-100 dark:bg-zinc-900">
        <tr>
          {cols.map((c, i) => (
            <th key={c} className="px-2 py-1">
              {c}
              {tc.handle(i)}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {rows.map((r, i) => (
          <tr key={i} className="border-b border-zinc-100 font-mono select-text dark:border-zinc-800">
            {cols.map((c) => (
              <td key={c} className="px-2 py-1">
                {r[c] ?? ""}
              </td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}
