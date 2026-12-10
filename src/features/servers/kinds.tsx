import { ChartLine, Cloud, Database, FolderOpen, Layers, MonitorPlay, RadioTower, Workflow } from "lucide-react";
import type { ConnectionConfig, DbKind, ServerConfig } from "../../lib/api";

/** Icon of a resource kind (Redis and S3 stand out from the SQL databases). */
export function KindIcon({ kind, className }: { kind: DbKind; className?: string }) {
  const C = kind === "redis" ? Layers : kind === "mqtt" ? RadioTower : kind === "influx" ? ChartLine : kind === "rdp" || kind === "vnc" ? MonitorPlay : kind === "nodered" ? Workflow : kind === "s3" ? Cloud : kind === "sftp" ? FolderOpen : Database;
  return <C className={className} />;
}

/** What a resource points at, as seen from its server: "127.0.0.1:3306 / sinlog", a bucket… */
export function resourceTarget(c: ConnectionConfig): string {
  if (c.kind === "sqlite") return c.sqlitePath ?? "";
  if (c.kind === "s3") return `${c.s3?.endpoint || `AWS ${c.s3?.region ?? ""}`}${c.s3?.bucket ? ` / ${c.s3.bucket}` : ""}`;
  if (c.kind === "mqtt") return `${c.host}:${c.port} · MQTT ${c.mqtt?.version === 3 ? "3.1.1" : "5"}${c.mqtt?.tls ? " · TLS" : ""}`;
  if (c.kind === "influx") return `${c.influx?.https ? "https" : "http"}://${c.host}:${c.port}${c.influx?.org ? ` · ${c.influx.org}` : ""}`;
  if (c.kind === "rdp" || c.kind === "vnc") return `${c.host === "127.0.0.1" || c.host === "localhost" || !c.host ? (c.ssh ? "il server stesso" : "questo computer") : c.host}:${c.port} · ${c.kind.toUpperCase()}`;
  if (c.kind === "nodered") return `${c.nodered?.https ? "https" : "http"}://${c.host === "127.0.0.1" || c.host === "localhost" || !c.host ? (c.ssh ? "il server stesso" : "questo computer") : c.host}:${c.port}${c.nodered?.path ? `/${c.nodered.path.replace(/^\/+/, "")}` : ""}`;
  if (c.kind === "redis") return `${c.host}:${c.port}${c.redisDb ? ` · db ${c.redisDb}` : ""}`;
  return `${c.host}:${c.port}${c.database ? ` / ${c.database}` : ""}`;
}

/** "utente@sinlog-acme" (port only when not 22), or "questo computer". */
export function serverTarget(s: Pick<ServerConfig, "ssh">): string {
  return s.ssh ? `${s.ssh.user}@${s.ssh.host}${s.ssh.port !== 22 ? `:${s.ssh.port}` : ""}` : "questo computer";
}

/** Sidebar dot colour: the chosen one, or grey (production stands out elsewhere: red strip, confirmations). */
export const serverDot = (s: Pick<ServerConfig, "color">) => s.color ?? "#a1a1aa";
