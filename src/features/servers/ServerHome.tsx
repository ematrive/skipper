/** «Panoramica» of a server: its resources, each started on demand, and the server's tools. */
import { Bot, BotOff, Box, Cpu, Flame, Lock, Eye, EyeOff, FileSearch, FolderOpen, ListChecks, Loader2, Pencil, Play, Plus, ScrollText, GanttChart, SquareTerminal, Star, Waypoints, Webhook } from "lucide-react";
import { useState } from "react";
import { agentsAllowed, api, setAgentsAllowed, toAppError, type ConnectionConfig, type ServerConfig } from "../../lib/api";
import { isDesktop, isFiles, KIND_NAME } from "../../lib/capabilities";
import { setWatched, useMonitor } from "../../lib/monitor";
import { InvestigationList } from "../agents/InvestigationDialog";
import { EnvImport } from "../laravel/EnvImport";
import { HealthBadge } from "./HealthBadge";
import { ServerStatusLine } from "./ServerMonitor";
import { hasLaravel, laravelApps, normAppPath } from "../laravel/apps";
import { KindIcon, resourceTarget, serverTarget } from "./kinds";
import { useDockerDetected } from "../../lib/docker";
import { openProcedures } from "../procedures/procApi";
import { TunnelsSummary } from "../tunnels/TunnelsSummary";
import { braveOn, braveTitle, useBrave } from "../../lib/brave";
import { openBrave } from "../terminal/BravePanel";

interface Props {
  server: ServerConfig;
  resources: ConnectionConfig[];
  openIds: Set<string>;
  onStart: (id: string) => void;
  onEditResource: (c: ConnectionConfig) => void;
  onNewResource: () => void;
  onTool: (t: "files" | "terminal" | "host" | "laravel" | "logs" | "docker" | "tunnels" | "timeline" | "api") => void;
  onChanged: () => void;
}

export function ServerHome({ server, resources, openIds, onStart, onEditResource, onNewResource, onTool, onChanged }: Props) {
  const braveNow = braveOn(useBrave(), server.id);
  const docker = useDockerDetected()[server.id];
  const mon = useMonitor();
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [envOpen, setEnvOpen] = useState(false);
  const canEnv = !!server.ssh && !!server.appPath?.trim();
  const def = server.defaultResource && resources.some((r) => r.id === server.defaultResource) ? server.defaultResource : null;

  const setDefault = async (id: string) => {
    setBusy(id);
    setError(null);
    try {
      await api.saveServer({ ...server, defaultResource: def === id ? null : id });
      onChanged();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(null);
    }
  };

  const toggleAgents = async (r: ConnectionConfig) => {
    setBusy(`ag-${r.id}`);
    setError(null);
    try {
      await setAgentsAllowed(r, !agentsAllowed(r));
      onChanged();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(null);
    }
  };

  const tool = (id: "files" | "terminal" | "host" | "laravel" | "logs" | "docker" | "tunnels" | "timeline" | "api", label: string, Icon: typeof Cpu, hint: string) => (
    <button className="flex items-start gap-3 rounded-lg border border-zinc-200 bg-white p-3 text-left hover:border-sky-400 dark:border-zinc-800 dark:bg-zinc-900/40 dark:hover:border-sky-700" onClick={() => onTool(id)}>
      <Icon className="mt-0.5 size-5 shrink-0 text-zinc-400" />
      <span>
        <span className="block font-medium">{label}</span>
        <span className="block text-xs text-zinc-500">{hint}</span>
      </span>
    </button>
  );

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto flex max-w-4xl flex-col gap-5 p-6">
        {server.ssh && <ServerStatusLine serverId={server.id} name={server.name} resources={resources} onHost={() => onTool("host")} />}
        <section>
          <div className="mb-2 flex items-center gap-2">
            <h2 className="font-semibold">Risorse</h2>
            <span className="text-xs text-zinc-500">raggiunte da {serverTarget(server)} · si avviano una alla volta</span>
            <div className="flex-1" />
            {canEnv && (
              <button className="btn" onClick={() => setEnvOpen(true)} title={`Legge ${server.appPath}/.env e propone database, Redis e broker MQTT con le loro credenziali`}>
                <FileSearch className="size-4" /> Rileva dal .env
              </button>
            )}
            <button className="btn" onClick={onNewResource}>
              <Plus className="size-4" /> Aggiungi risorsa
            </button>
          </div>
          {envOpen && (
            <div className="mb-3">
              <EnvImport server={server} onClose={() => setEnvOpen(false)} onAdded={onChanged} />
            </div>
          )}
          {error && <p className="mb-2 rounded-md bg-red-50 p-2 text-sm text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
          {resources.length === 0 ? (
            <div className="rounded-lg border border-dashed border-zinc-300 p-6 text-center text-zinc-500 dark:border-zinc-700">
              <p>Nessuna risorsa su questo server.</p>
              <p className="mt-1 text-xs">Aggiungi i database (MySQL, PostgreSQL, SQL Server, Oracle…), Redis, broker MQTT o S3 raggiungibili da qui: il tunnel SSH è già configurato.{canEnv ? " Con «Rileva dal .env» li legge dall'app Laravel." : ""}</p>
              <button className="btn btn-primary mt-3" onClick={onNewResource}>
                <Plus className="size-4" /> Aggiungi risorsa
              </button>
            </div>
          ) : (
            <ul className="divide-y divide-zinc-200 overflow-hidden rounded-lg border border-zinc-200 bg-white dark:divide-zinc-800 dark:border-zinc-800 dark:bg-zinc-900/40">
              {resources.map((r) => {
                const open = openIds.has(r.id);
                const watched = !!mon?.watched.includes(r.id);
                return (
                  <li key={r.id} className="group flex items-center gap-3 px-3 py-2.5 hover:bg-zinc-50 dark:hover:bg-zinc-800/40" onDoubleClick={() => onStart(r.id)}>
                    <KindIcon kind={r.kind} className="size-5 shrink-0 text-zinc-400" />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <span className="truncate font-medium">{r.name}</span>
                        {def === r.id && <span className="rounded bg-amber-100 px-1 text-[10px] font-semibold text-amber-800 dark:bg-amber-950 dark:text-amber-300">predefinita</span>}
                        <HealthBadge mon={mon} id={r.id} />
                        {r.readOnly && (
                          <span className="flex items-center gap-0.5 rounded bg-zinc-200 px-1 text-[10px] font-semibold text-zinc-700 dark:bg-zinc-800 dark:text-zinc-300" title="Skipper rifiuta ogni modifica a questa risorsa">
                            <Lock className="size-2.5" /> sola lettura
                          </span>
                        )}
                        {r.kind === "nodered" && r.nodered?.sandbox && !r.production && <span className="rounded bg-violet-100 px-1 text-[10px] font-semibold text-violet-800 dark:bg-violet-950 dark:text-violet-300" title="Node-RED di prova: gli agenti modificano e provano i flussi senza chiedere l'approvazione">di prova</span>}
                        {open && <span className="flex items-center gap-1 text-xs text-emerald-600"><span className="size-1.5 rounded-full bg-emerald-500" /> connessa</span>}
                        {server.agents && !isFiles(r.kind) && !agentsAllowed(r) && (
                          <span className="rounded bg-zinc-200 px-1 text-[10px] font-semibold text-zinc-600 dark:bg-zinc-800 dark:text-zinc-400" title="Gli agenti avviati sul server non vedono questa risorsa">
                            esclusa dagli agenti
                          </span>
                        )}
                      </div>
                      <div className="truncate text-xs text-zinc-500">
                        {KIND_NAME[r.kind]} · {resourceTarget(r)}
                        {r.appPath && normAppPath(r.appPath) !== normAppPath(server.appPath ?? "") ? ` · app ${laravelApps(server, []).find((a) => a.path === normAppPath(r.appPath!))?.name ?? r.appPath}` : ""}
                      </div>
                    </div>
                    <button
                      className={`rounded p-1 ${def === r.id ? "text-amber-500" : "text-zinc-400 opacity-60 group-hover:opacity-100 hover:text-amber-500"}`}
                      title={def === r.id ? "Risorsa predefinita (doppio clic sul server nella barra laterale): clic per toglierla" : "Rendi predefinita: si apre con un doppio clic sul server nella barra laterale"}
                      onClick={() => void setDefault(r.id)}
                      disabled={busy === r.id}
                    >
                      {busy === r.id ? <Loader2 className="size-4 animate-spin" /> : <Star className={`size-4 ${def === r.id ? "fill-current" : ""}`} />}
                    </button>
                    {server.agents && !isFiles(r.kind) && !isDesktop(r.kind) && (
                      <button
                        className={`rounded p-1 ${agentsAllowed(r) ? "text-zinc-400 opacity-60 group-hover:opacity-100 hover:text-violet-600" : "text-zinc-500 hover:text-violet-600"}`}
                        title={agentsAllowed(r) ? "Disponibile agli agenti (sola lettura): clic per escluderla, per esempio il database di un fornitore" : "Esclusa dagli agenti: clic per renderla disponibile"}
                        onClick={() => void toggleAgents(r)}
                        disabled={busy === `ag-${r.id}`}
                      >
                        {busy === `ag-${r.id}` ? <Loader2 className="size-4 animate-spin" /> : agentsAllowed(r) ? <Bot className="size-4" /> : <BotOff className="size-4" />}
                      </button>
                    )}
                    {!isDesktop(r.kind) && (
                    <button
                      className={`rounded p-1 ${watched ? "text-sky-600 hover:text-zinc-500" : "text-zinc-400 opacity-60 group-hover:opacity-100 hover:text-sky-600"}`}
                      title={watched ? "Monitorata (controlli in background e notifiche): clic per smettere" : "Monitora: controlli in background e notifiche"}
                      onClick={() => void setWatched(r.id, !watched)}
                    >
                      {watched ? <Eye className="size-4" /> : <EyeOff className="size-4" />}
                    </button>
                    )}
                    <button className="rounded p-1 text-zinc-400 opacity-60 group-hover:opacity-100 hover:text-zinc-700 dark:hover:text-zinc-200" title="Modifica la risorsa" onClick={() => onEditResource(r)}>
                      <Pencil className="size-4" />
                    </button>
                    <button className={`btn ${open ? "" : "btn-primary"} shrink-0`} onClick={() => onStart(r.id)}>
                      <Play className="size-4" /> {open ? "Apri" : "Avvia"}
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </section>

        {server.ssh && (server.tunnels?.length ?? 0) > 0 && <TunnelsSummary server={server} onOpen={() => onTool("tunnels")} />}


        {server.ssh && server.agents && <InvestigationList serverId={server.id} />}

        {server.ssh ? (
          <section>
            <h2 className="mb-2 font-semibold">Strumenti del server</h2>
            <div className="grid gap-2 sm:grid-cols-3">
              {tool("files", "File", FolderOpen, server.startPath || server.appPath || "cartella home")}
              {tool("terminal", "Terminale", SquareTerminal, `shell come ${server.ssh.user}`)}
              {tool("host", "Host", Cpu, "stato e monitoraggio, carico, dischi, servizi")}
              {hasLaravel(server, resources) && tool("laravel", "Laravel", Flame, "stato e azioni, code, migrazioni, Artisan")}
              {tool("logs", "Log", ScrollText, "errori Laravel, ricerca, nginx")}
              {docker?.installed && tool("docker", "Docker", Box, `container, log, azioni${docker.version ? ` · Docker ${docker.version}` : ""}`)}
              {tool("timeline", "Timeline", GanttChart, "cosa è successo e quando")}
              {tool("api", "API", Webhook, "chiamate HTTP tramite il server")}
              {tool("tunnels", "Tunnel", Waypoints, (server.tunnels?.length ?? 0) > 0 ? `${server.tunnels!.length} device della rete del cliente` : "device della rete del cliente: RDP, Node-RED…")}
              <button className="flex items-start gap-3 rounded-lg border border-zinc-200 bg-white p-3 text-left hover:border-sky-400 dark:border-zinc-800 dark:bg-zinc-900/40 dark:hover:border-sky-700" onClick={() => openProcedures(server.id)}>
                <ListChecks className="mt-0.5 size-5 shrink-0 text-zinc-400" />
                <span>
                  <span className="block font-medium">Procedure</span>
                  <span className="block text-xs text-zinc-500">operazioni standard: nuovo utente SinLog…</span>
                </span>
              </button>
              {server.agents && server.brave && (
                <button
                  className={`flex items-start gap-3 rounded-lg border p-3 text-left ${braveNow ? "border-red-500 bg-red-50 dark:border-red-800 dark:bg-red-950/40" : "border-zinc-200 bg-white hover:border-red-400 dark:border-zinc-800 dark:bg-zinc-900/40 dark:hover:border-red-800"}`}
                  onClick={() => openBrave(server.id)}
                  title={braveNow ? braveTitle(braveNow) : "Modalità brave: sudo senza password a tempo per Claude Code del Mac, per le emergenze"}
                >
                  <Flame className={`mt-0.5 size-5 shrink-0 text-red-600 ${braveNow ? "brave-flicker" : ""}`} />
                  <span>
                    <span className="block font-medium text-red-700 dark:text-red-400">Brave</span>
                    <span className="block text-xs text-zinc-500">
                      {braveNow ? `sudo senza password fino alle ${new Date(braveNow.until).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" })}${braveNow.mine ? "" : `, acceso da ${braveNow.by ?? "un collega"}`}` : "sudo senza password a tempo, per le emergenze"}
                    </span>
                  </span>
                </button>
              )}
            </div>
          </section>
        ) : (
          <section>
            <h2 className="mb-2 font-semibold">Strumenti del server</h2>
            <div className="grid gap-2 sm:grid-cols-3">
              {tool("api", "API", Webhook, "chiamate HTTP da questo computer")}
              {tool("timeline", "Timeline", GanttChart, "cosa è successo e quando")}
            </div>
            <p className="mt-2 text-xs text-zinc-500">Server locale: le risorse si raggiungono direttamente da questo computer (File, Terminale e Host sono disponibili solo per i server SSH).</p>
          </section>
        )}
      </div>
    </div>
  );
}
