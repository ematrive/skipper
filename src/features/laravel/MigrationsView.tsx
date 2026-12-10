/** Laravel migrations: the `migrations` table by batch, and the files on the server not run yet. */
import { Copy, Loader2, RefreshCw } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { laravelApi, toAppError, type ConnectionConfig, type Migrations } from "../../lib/api";
import { HelpButton } from "../help/HelpButton";

export function MigrationsView({ conn, schema }: { conn: ConnectionConfig; schema: string }) {
  const [m, setM] = useState<Migrations | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    setBusy(true);
    setError(null);
    laravelApi
      .migrations(conn.id, schema)
      .then(setM, (e) => setError(toAppError(e).message))
      .finally(() => setBusy(false));
  }, [conn.id, schema]);
  useEffect(load, [load]);

  const batches = new Map<number, string[]>();
  for (const [name, b] of m?.ran ?? []) batches.set(b, [...(batches.get(b) ?? []), name]);
  const cmd = `php ${conn.appPath ? `${conn.appPath.replace(/\/$/, "")}/` : ""}artisan migrate --pretend`;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="font-medium">Migrazioni</span>
        <span className="text-xs text-zinc-500">
          {m ? `${m.ran.length} eseguite in ${batches.size} batch${m.pending ? ` · ${m.pending.length} da eseguire` : ""}` : ""}
        </span>
        <div className="flex-1" />
        <button className="btn px-2 py-1 text-xs" onClick={load} disabled={busy}>
          {busy ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />} Aggiorna
        </button>
        <HelpButton topic="server-e-code#migrazioni" />
      </div>
      {error && <p className="m-3 rounded-md bg-red-50 p-3 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      <div className="min-h-0 flex-1 overflow-auto p-3 text-sm">
        {m?.pending && m.pending.length > 0 && (
          <section className="mb-4 rounded-lg border border-amber-300 bg-amber-50/60 p-3 dark:border-amber-800 dark:bg-amber-950/30">
            <h3 className="mb-1 font-semibold text-amber-800 dark:text-amber-300">Da eseguire ({m.pending.length})</h3>
            <p className="mb-2 text-xs text-zinc-600 dark:text-zinc-400">
              File in database/migrations che non sono nella tabella. Skipper non le esegue: per vedere l'SQL che girerebbe usa nel terminale{" "}
              <code className="rounded bg-zinc-200 px-1 dark:bg-zinc-800">{cmd}</code>
              <button className="ml-1 align-middle text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200" title="Copia il comando" onClick={() => void navigator.clipboard.writeText(cmd)}>
                <Copy className="inline size-3.5" />
              </button>
            </p>
            <ul className="font-mono text-xs select-text">
              {m.pending.map((p) => (
                <li key={p}>{p}</li>
              ))}
            </ul>
          </section>
        )}
        {m?.pending?.length === 0 && <p className="mb-3 text-xs text-emerald-700 dark:text-emerald-400">Tutte le migrazioni in database/migrations sono state eseguite.</p>}
        {m?.filesNote && <p className="mb-3 text-xs text-zinc-500">File non confrontati: {m.filesNote}.</p>}
        {[...batches.entries()].map(([b, names]) => (
          <section key={b} className="mb-3">
            <h3 className="mb-1 text-xs font-semibold tracking-wide text-zinc-500 uppercase">
              Batch {b}
              {b === Math.max(...batches.keys()) ? " · l'ultimo (quello che annullerebbe migrate:rollback)" : ""}
            </h3>
            <ul className="font-mono text-xs select-text">
              {names.map((n) => (
                <li key={n} className="border-b border-zinc-100 py-0.5 dark:border-zinc-800">
                  {n}
                </li>
              ))}
            </ul>
          </section>
        ))}
        {m && !m.ran.length && <p className="text-zinc-500">La tabella migrations è vuota.</p>}
      </div>
    </div>
  );
}
