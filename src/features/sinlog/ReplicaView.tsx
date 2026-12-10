import { RefreshCw } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { errMsg, sinlogApi, type ConnectionConfig, type ReplicaChannel, type ResultSet } from "../../lib/api";
import { ResultGrid } from "../sql/ResultGrid";
import { useActive } from "../../lib/active";

export function replicaLevel(c: ReplicaChannel): "ok" | "warn" | "bad" {
  if (c.ioRunning !== "Yes" || c.sqlRunning !== "Yes" || c.lastError) return "bad";
  if (c.secondsBehind == null || c.secondsBehind > 300) return "warn";
  return "ok";
}

const LEVEL = { ok: "text-emerald-600", warn: "text-amber-600", bad: "text-red-600" };

export function ReplicaView({ conn }: { conn: ConnectionConfig }) {
  const [data, setData] = useState<{ channels: ReplicaChannel[]; raw: ResultSet } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [auto, setAuto] = useState(true);
  const active = useActive();
  const refresh = useCallback(() => {
    sinlogApi.replicaStatus(conn.id).then(
      (d) => (setData(d), setError(null)),
      (e) => setError(errMsg(e)),
    );
  }, [conn.id]);
  useEffect(() => {
    refresh();
  }, [refresh]);
  useEffect(() => {
    if (!auto || !active) return;
    const t = setInterval(refresh, 10_000);
    return () => clearInterval(t);
  }, [auto, active, refresh]);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="font-semibold">Stato replica</span>
        <div className="flex-1" />
        <label className="flex items-center gap-1 text-xs text-zinc-500">
          <input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} /> aggiorna ogni 10 s
        </label>
        <button className="btn px-2 py-1" onClick={refresh}>
          <RefreshCw className="size-3.5" />
        </button>
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      {data && !data.channels.length && <p className="p-6 text-zinc-500">Questo server non è configurato come replica.</p>}
      {data && data.channels.length > 0 && (
        <>
          <table className="m-3 text-left text-sm">
            <thead className="text-xs text-zinc-500">
              <tr>
                <th className="px-3 py-1">Canale</th>
                <th className="px-3 py-1">Sorgente</th>
                <th className="px-3 py-1">IO</th>
                <th className="px-3 py-1">SQL</th>
                <th className="px-3 py-1 text-right">Ritardo</th>
                <th className="px-3 py-1">Errore</th>
              </tr>
            </thead>
            <tbody>
              {data.channels.map((c, i) => (
                <tr key={i} className="border-b border-zinc-100 dark:border-zinc-800">
                  <td className="px-3 py-1 font-mono">{c.channel || "(predefinito)"}</td>
                  <td className="px-3 py-1 font-mono">{c.source}</td>
                  <td className={`px-3 py-1 font-semibold ${c.ioRunning === "Yes" ? LEVEL.ok : LEVEL.bad}`}>{c.ioRunning}</td>
                  <td className={`px-3 py-1 font-semibold ${c.sqlRunning === "Yes" ? LEVEL.ok : LEVEL.bad}`}>{c.sqlRunning}</td>
                  <td className={`px-3 py-1 text-right font-mono ${LEVEL[replicaLevel(c)]}`}>{c.secondsBehind == null ? "—" : `${c.secondsBehind} s`}</td>
                  <td className="max-w-xl px-3 py-1 text-red-700 select-text dark:text-red-400">{c.lastError}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <div className="min-h-0 flex-1 border-t border-zinc-200 dark:border-zinc-800">
            <ResultGrid result={data.raw} toolbar />
          </div>
        </>
      )}
    </div>
  );
}
