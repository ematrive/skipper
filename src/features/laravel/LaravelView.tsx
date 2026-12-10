/**
 * «Laravel» section of a server: the app's state and safe actions, its databases and Redis (queues, failed jobs,
 * migrations: links that open the resource on that tab), the live log and errors, Artisan, routes and the .env.
 * Shown when the server has SSH and an app path (its own or a resource's, see apps.ts).
 */
import { DatabaseZap, FileSearch, FileText, Layers, ListOrdered, ScrollText, SquareTerminal, Webhook } from "lucide-react";
import { useMemo, useState } from "react";
import { serverConn, type ConnectionConfig, type ServerConfig } from "../../lib/api";
import { isSql, KIND_NAME, supports } from "../../lib/capabilities";
import { usePaneSize } from "../../lib/colwidths";
import { navigate } from "../../lib/nav";
import { HelpButton } from "../help/HelpButton";
import { KindIcon } from "../servers/kinds";
import { LogPanel } from "../sinlog/LogPanel";
import { AppPicker } from "./AppPicker";
import { laravelApps } from "./apps";
import { EnvImport } from "./EnvImport";
import { LaravelPanel } from "./LaravelPanel";

export function LaravelView({ server, resources, onSection, onChanged }: { server: ServerConfig; resources: ConnectionConfig[]; onSection: (s: string) => void; onChanged: () => void }) {
  const sc = useMemo(() => serverConn(server), [server]);
  const apps = useMemo(() => laravelApps(server, resources), [server, resources]);
  const [path, setPath] = useState(apps[0]?.path ?? "");
  const app = apps.find((a) => a.path === path) ?? apps[0];
  const [log, setLog] = useState(false);
  const [env, setEnv] = useState(false);
  const bottom = usePaneSize("laravelLog", { axis: "y", def: 320, min: 140, max: 1400, edge: "start", reserve: 140 });
  if (!app) return <p className="p-4 text-zinc-500">Nessuna app Laravel: indica il percorso dell'app nel server o in una risorsa.</p>;
  const sql = app.resources.filter((r) => isSql(r.kind) && supports(r.kind, "queues"));
  const redis = app.resources.filter((r) => r.kind === "redis");
  const link = (label: string, icon: React.ReactNode, onClick: () => void, title?: string) => (
    <button className="btn px-2 py-1 text-xs" onClick={onClick} title={title}>
      {icon} {label}
    </button>
  );

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="font-semibold">Laravel</span>
        <AppPicker apps={apps} value={app.path} onChange={setPath} />
        <div className="flex-1" />
        <HelpButton topic="server-e-code#laravel" />
      </div>
      <div className="min-h-0 flex-1 space-y-5 overflow-auto p-3">
        <LaravelPanel key={app.path} server={sc} apps={resources} app={app.path} />

        <section>
          <h3 className="mb-1 font-semibold">
            Database e code <span className="text-xs font-normal text-zinc-500">· si aprono sulla risorsa, connessa come sempre</span>
          </h3>
          {!sql.length && !redis.length ? (
            <p className="text-xs text-zinc-500">
              Nessuna risorsa di questa app.{" "}
              <button className="text-sky-600 hover:underline" onClick={() => setEnv(true)}>
                Rileva dal .env
              </button>
            </p>
          ) : (
            <ul className="divide-y divide-zinc-200 rounded-lg border border-zinc-200 dark:divide-zinc-800 dark:border-zinc-800">
              {[...sql, ...redis].map((r) => (
                <li key={r.id} className="flex flex-wrap items-center gap-2 px-3 py-2">
                  <KindIcon kind={r.kind} className="size-4 text-zinc-400" />
                  <span className="font-medium">{r.name}</span>
                  <span className="text-xs text-zinc-500">{KIND_NAME[r.kind]}</span>
                  <div className="flex-1" />
                  {r.kind === "redis" ? (
                    link("Code Laravel", <Layers className="size-3.5" />, () => navigate({ type: "redisTab", connId: r.id, tab: "queues" }), "Code Laravel su Redis: in attesa, riservate, ritardate")
                  ) : (
                    <>
                      {link("Code e job falliti", <ListOrdered className="size-3.5" />, () => navigate({ type: "sqlTab", connId: r.id, tab: "queues" }), "Tabelle jobs e failed_jobs: riepilogo, retry, forget")}
                      {link("Migrazioni", <DatabaseZap className="size-3.5" />, () => navigate({ type: "sqlTab", connId: r.id, tab: "migrations" }), "Migrazioni eseguite e in attesa")}
                    </>
                  )}
                </li>
              ))}
            </ul>
          )}
        </section>

        <section>
          <h3 className="mb-1 font-semibold">Log e strumenti</h3>
          <div className="flex flex-wrap items-center gap-1.5">
            {link("Log in tempo reale", <ScrollText className="size-3.5" />, () => setLog(true), `${app.path}/storage/logs`)}
            {link("Errori Laravel", <FileSearch className="size-3.5" />, () => onSection("logs"), "Errori raggruppati, ricerca nei log")}
            {link("Artisan…", <SquareTerminal className="size-3.5" />, () => navigate({ type: "terminal", connId: server.id, artisan: app.path }), "Comandi artisan e Tinker, nel terminale")}
            {link("Rotte (API)", <Webhook className="size-3.5" />, () => navigate({ type: "api", connId: server.id }), "Le rotte dell'app nello strumento API")}
            {link("Rileva dal .env", <FileText className="size-3.5" />, () => setEnv(true), "Risorse da aggiungere lette dal .env dell'app")}
          </div>
        </section>
      </div>
      {log && (
        <div className="relative min-h-0 shrink-0 border-t border-zinc-200 dark:border-zinc-800" style={{ height: bottom.size }}>
          {bottom.handle}
          <LogPanel key={app.path} conn={sc} appPath={app.path} source={{ type: "laravel" }} title={`Log Laravel · ${app.path}`} onClose={() => setLog(false)} />
        </div>
      )}
      {env && <EnvImport server={server} appPath={app.path} onClose={() => setEnv(false)} onAdded={onChanged} />}
    </div>
  );
}
