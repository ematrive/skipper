/** «Rileva dal .env»: the databases, Redis and MQTT brokers of the Laravel app, to add in one go. */
import { FileSearch, Loader2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { api, envToConnection, laravelApi, toAppError, type EnvResource, type ServerConfig } from "../../lib/api";
import { KIND_NAME } from "../../lib/capabilities";
import { KindIcon } from "../servers/kinds";
import { normAppPath } from "./apps";

/** `appPath`: the app whose .env is read (default: the server's); the resources added belong to it. */
export function EnvImport({ server, appPath, onClose, onAdded }: { server: ServerConfig; appPath?: string; onClose: () => void; onAdded: () => void }) {
  const own = !appPath || normAppPath(appPath) === normAppPath(server.appPath ?? "");
  const [found, setFound] = useState<EnvResource[] | null>(null);
  const [names, setNames] = useState<string[]>([]);
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    laravelApi.envResources(server.id, own ? null : appPath).then(
      (f) => {
        setFound(f);
        setNames(f.map((r) => r.name));
        setPicked(new Set(f.flatMap((r, i) => (r.exists ? [] : [i]))));
      },
      (e) => setError(toAppError(e).message),
    );
  }, [server.id, appPath]);

  const add = async () => {
    if (!found) return;
    setBusy(true);
    setError(null);
    try {
      for (const i of [...picked].sort()) {
        const r = found[i];
        await api.saveConnection({ ...envToConnection(r, server), name: names[i].trim() || r.name, appPath: own ? null : normAppPath(appPath!) }, { dbPassword: r.password ?? undefined });
      }
      onAdded();
      onClose();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="anim-slide-down rounded-lg border border-sky-300 bg-sky-50/50 p-3 dark:border-sky-900 dark:bg-sky-950/20">
      <div className="mb-2 flex items-center gap-2">
        <FileSearch className="size-4 text-sky-600" />
        <span className="font-medium">Risorse nel .env di {own ? server.appPath : appPath}</span>
        <button className="ml-auto rounded p-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={onClose}>
          <X className="size-4" />
        </button>
      </div>
      {error && <p className="mb-2 rounded-md bg-red-50 p-2 text-sm text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      {!found && !error && (
        <p className="flex items-center gap-2 text-sm text-zinc-500">
          <Loader2 className="size-4 animate-spin" /> Lettura del .env…
        </p>
      )}
      {found && !found.length && <p className="text-sm text-zinc-500">Nel .env non ci sono database, Redis o broker MQTT raggiungibili (DB_HOST, REDIS_HOST, MQTT_HOST…).</p>}
      {found && found.length > 0 && (
        <>
          <ul className="space-y-1">
            {found.map((r, i) => (
              <li key={i} className="flex items-center gap-2 text-sm">
                <input type="checkbox" checked={picked.has(i)} onChange={(e) => setPicked((p) => (e.target.checked ? new Set(p).add(i) : new Set([...p].filter((x) => x !== i))))} />
                <KindIcon kind={r.kind} className="size-4 shrink-0 text-zinc-400" />
                <input className="field w-40 py-0.5 text-sm" value={names[i] ?? ""} onChange={(e) => setNames((n) => n.map((x, j) => (j === i ? e.target.value : x)))} />
                <span className="min-w-0 flex-1 truncate text-xs text-zinc-500" title={`dalle chiavi ${r.source}`}>
                  {KIND_NAME[r.kind]} · {r.host}:{r.port}
                  {r.database ? ` / ${r.database}` : ""}
                  {r.redisDb ? ` · db ${r.redisDb}` : ""}
                  {r.username ? ` · ${r.username}` : ""}
                  {r.password ? " · con password" : ""} · {r.source}
                </span>
                {r.exists && <span className="rounded bg-zinc-200 px-1 text-[10px] text-zinc-600 dark:bg-zinc-800 dark:text-zinc-400">già presente</span>}
              </li>
            ))}
          </ul>
          <div className="mt-3 flex items-center gap-2">
            <button className="btn btn-primary" onClick={() => void add()} disabled={busy || !picked.size}>
              {busy && <Loader2 className="size-4 animate-spin" />} Aggiungi {picked.size} {picked.size === 1 ? "risorsa" : "risorse"}
            </button>
            <span className="text-xs text-zinc-500">Le password vanno nel portachiavi del Mac; host e porte sono quelli visti dal server.</span>
          </div>
        </>
      )}
    </div>
  );
}
