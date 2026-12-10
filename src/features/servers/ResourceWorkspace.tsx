import { Loader2, NotebookText, Pencil, Plug, Unplug } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, toAppError, withHostKeyPrompt, type ConnectionConfig } from "../../lib/api";
import { useActive } from "../../lib/active";
import { isDesktop, isFiles, isWeb } from "../../lib/capabilities";
import { Markdown } from "../help/Markdown";
import { DesktopView, FileServerWorkspace, InfluxWorkspace, MqttWorkspace, NodeRedView, RedisWorkspace, SqlWorkspace } from "../views";
import { NodeRedOffline } from "../nodered/service";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { KindIcon, resourceTarget } from "./kinds";

/** Bottom line of a connected workspace: route, how long it has been open, latency measured every minute while visible. */
export function StatusBar({ conn, version }: { conn: ConnectionConfig; version: string | null }) {
  const active = useActive();
  const [since] = useState(() => Date.now());
  const [ping, setPing] = useState<{ ms: number } | { error: string } | null>(null);
  const [, tick] = useState(0);
  useEffect(() => {
    if (!active) return;
    let live = true;
    const measure = () =>
      invoke<number>("ping_connection", { id: conn.id }).then(
        (ms) => live && setPing({ ms }),
        (e) => live && setPing({ error: toAppError(e).message }),
      );
    measure();
    const t = window.setInterval(() => {
      measure();
      tick((n) => n + 1);
    }, 60_000);
    return () => {
      live = false;
      window.clearInterval(t);
    };
  }, [active, conn.id]);
  const mins = Math.floor((Date.now() - since) / 60_000);
  const level = !ping ? "pending" : "error" in ping ? "bad" : ping.ms > 300 ? "warn" : "ok";
  const dot = { pending: "bg-zinc-400", ok: "bg-emerald-500", warn: "bg-amber-500", bad: "bg-red-600" }[level];
  return (
    <footer className="flex shrink-0 items-center gap-3 border-t border-zinc-200 bg-zinc-100/60 px-3 py-0.5 text-[11px] text-zinc-500 dark:border-zinc-800 dark:bg-zinc-900/60">
      <span className="flex items-center gap-1.5" title={ping && "error" in ping ? ping.error : "Latenza misurata ogni minuto mentre la connessione è visibile"}>
        <span className={`inline-block size-1.5 rounded-full ${dot}`} />
        {!ping ? "misuro la latenza…" : "error" in ping ? `non risponde: ${ping.error}` : `latenza ${ping.ms} ms${level === "warn" ? " (lenta)" : ""}`}
      </span>
      <span>{conn.ssh && conn.kind !== "sftp" ? `via SSH ${conn.ssh.user}@${conn.ssh.host}` : conn.kind === "sqlite" ? "file locale" : "collegamento diretto"}</span>
      {version && <span>{version}</span>}
      <span className="ml-auto">{mins < 1 ? "connessa ora" : `connessa da ${mins < 60 ? `${mins} min` : `${Math.floor(mins / 60)} h ${mins % 60} min`}`}</span>
    </footer>
  );
}

/** Workspace of a resource (database, Redis, S3): header + its workspace once connected. */
export function ResourceWorkspace({
  conn,
  isOpen,
  onEdit,
  onChanged,
  autoConnect,
  onAutoConnect,
  compact,
  secondary,
}: {
  conn?: ConnectionConfig;
  isOpen: boolean;
  onEdit: (c: ConnectionConfig) => void;
  onChanged: () => void;
  autoConnect?: boolean;
  onAutoConnect?: () => void;
  /** Half width (side-by-side): shorter header. */
  compact?: boolean;
  /** Second pane of a connection already shown on the left. */
  secondary?: boolean;
}) {
  const [busy, setBusy] = useState(false);
  const [info, setInfo] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [showNotes, setShowNotes] = useState(false);
  const connectRef = useRef<() => void>(() => {});
  useEffect(() => {
    if (!autoConnect) return;
    onAutoConnect?.();
    if (!isOpen && !busy) connectRef.current();
  }, [autoConnect]); // eslint-disable-line react-hooks/exhaustive-deps
  if (!conn) return null;

  const connect = async () => {
    setBusy(true);
    setError(null);
    try {
      const r = await withHostKeyPrompt(() => api.openConnection(conn.id));
      setInfo(r.serverVersion);
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
      onChanged();
    }
  };
  connectRef.current = connect;
  const disconnect = async () => {
    await api.closeConnection(conn.id);
    setInfo(null);
    onChanged();
  };

  return (
    <div className="flex h-full flex-col">
      <header className="flex items-center gap-3 border-b border-zinc-200 px-4 py-1.5 dark:border-zinc-800">
        <h2 className="flex min-w-0 shrink items-center gap-1.5 truncate font-semibold" title={conn.name}>
          <KindIcon kind={conn.kind} className="size-4 shrink-0 opacity-60" />
          {conn.name}
        </h2>
        <span className="min-w-0 truncate text-zinc-500">{resourceTarget(conn)}</span>
        {isOpen && info && !compact && <span className="text-xs text-zinc-400">{info}</span>}
        <div className="flex-1" />
        {conn.notes?.trim() && (
          <button className={`btn ${showNotes ? "border-sky-500" : ""}`} onClick={() => setShowNotes(!showNotes)} title="Note sulla risorsa (dal campo «Note»)">
            <NotebookText className="size-4" /> {compact ? "" : "Note"}
          </button>
        )}
        <button className="btn" onClick={() => onEdit(conn)} title="Modifica la risorsa (host, utente, password, database)">
          <Pencil className="size-4" /> {compact ? "" : "Modifica"}
        </button>
        {isOpen ? (
          <button className="btn" onClick={disconnect} title="Disconnetti">
            <Unplug className="size-4" /> {compact ? "" : "Disconnetti"}
          </button>
        ) : (
          <button className="btn btn-primary" onClick={connect} disabled={busy}>
            {busy ? <Loader2 className="size-4 animate-spin" /> : <Plug className="size-4" />} Connetti
          </button>
        )}
      </header>
      {showNotes && conn.notes?.trim() && (
        <div className="anim-slide-down max-h-[40%] shrink-0 overflow-auto border-b border-amber-200 bg-amber-50/70 px-4 py-2 text-sm select-text dark:border-amber-900 dark:bg-amber-950/30">
          <div className="mb-1 flex items-center gap-2 text-xs text-zinc-500">
            <NotebookText className="size-3.5" /> Note su {conn.name}
            {conn.share && <span>· condivise con il team</span>}
            <button className="ml-auto underline hover:text-zinc-700 dark:hover:text-zinc-300" onClick={() => onEdit(conn)}>
              modifica
            </button>
          </div>
          <Markdown source={conn.notes} ctx={{ image: () => undefined, link: (href) => /^https?:\/\//.test(href) && void openUrl(href) }} />
        </div>
      )}
      {error && <p className="m-4 rounded-md bg-red-50 p-3 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      {error && !isOpen && conn.kind === "nodered" && <NodeRedOffline conn={conn} />}
      {isOpen && isFiles(conn.kind) && (
        <div className="min-h-0 flex-1">
          <FileServerWorkspace conn={conn} secondary={secondary} />
        </div>
      )}
      {isOpen && conn.kind === "mqtt" && (
        <div className="min-h-0 flex-1">
          <MqttWorkspace conn={conn} />
        </div>
      )}
      {isOpen && conn.kind === "influx" && (
        <div className="min-h-0 flex-1">
          <InfluxWorkspace conn={conn} secondary={secondary} />
        </div>
      )}
      {isOpen && isDesktop(conn.kind) && (
        <div className="min-h-0 flex-1">
          <DesktopView conn={conn} />
        </div>
      )}
      {isOpen && isWeb(conn.kind) && (
        <div className="min-h-0 flex-1">
          <NodeRedView conn={conn} />
        </div>
      )}
      {isOpen && conn.kind !== "redis" && conn.kind !== "mqtt" && conn.kind !== "influx" && !isFiles(conn.kind) && !isDesktop(conn.kind) && !isWeb(conn.kind) && (
        <div className="min-h-0 flex-1">
          <SqlWorkspace conn={conn} secondary={secondary} />
        </div>
      )}
      {isOpen && conn.kind === "redis" && (
        <div className="min-h-0 flex-1">
          <RedisWorkspace conn={conn} />
        </div>
      )}
      {isOpen && !isDesktop(conn.kind) && <StatusBar key={conn.id} conn={conn} version={info} />}
      {!isOpen && !error && (
        <div className="flex flex-1 items-center justify-center text-zinc-500">
          <button className="btn btn-primary" onClick={connect} disabled={busy}>
            {busy ? <Loader2 className="size-4 animate-spin" /> : <Plug className="size-4" />} Connetti a {conn.name}
          </button>
        </div>
      )}
    </div>
  );
}
