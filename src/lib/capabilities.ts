/** What each kind of connection can do: the drivers outside sqlx (SQL Server, Oracle) only have the core
 *  features (tree, grid, editor, export, search, «Info»). */
import type { DbKind } from "./api";
import type { Dialect } from "./sqlbuild";

export type Feature =
  | "dump" // mysqldump / pg_dump (CSV/JSON archives are plain exports)
  | "restore"
  | "users"
  | "alter" // structure editor
  | "import" // CSV import
  | "copy" // export to another connection, quick copy, drag & drop
  | "datadiff"
  | "schemadiff"
  | "multiquery"
  | "queues" // Laravel queues on the DB
  | "processes";

export const KIND_NAME: Record<DbKind, string> = { mysql: "MySQL / MariaDB", postgres: "PostgreSQL", sqlite: "SQLite", redis: "Redis", mssql: "SQL Server", oracle: "Oracle", sftp: "SFTP (file)", s3: "S3 / compatibili (file)", mqtt: "MQTT (broker)", influx: "InfluxDB 2.x (serie temporali)", rdp: "Desktop remoto (RDP, Windows)", vnc: "Schermo VNC (pannelli, HMI, Linux)", nodered: "Node-RED (flussi)" };
export const KIND_SHORT: Record<DbKind, string> = { mysql: "MySQL", postgres: "PG", sqlite: "SQLite", redis: "Redis", mssql: "MSSQL", oracle: "ORA", sftp: "SFTP", s3: "S3", mqtt: "MQTT", influx: "Influx", rdp: "RDP", vnc: "VNC", nodered: "Node-RED" };

/** SQL connections that run on a driver outside sqlx. */
export const isNative = (k: DbKind) => k === "mssql" || k === "oracle";

/** File connections (SFTP, S3): a file browser instead of a database workspace. */
export const isFiles = (k: DbKind) => k === "sftp" || k === "s3";

/** Message brokers (MQTT): their own workspace, no SQL, no dashboard checks. */
export const isBroker = (k: DbKind) => k === "mqtt";

/** Time series (InfluxDB): their own read-only workspace, no SQL, no dashboard checks. */
export const isTimeseries = (k: DbKind) => k === "influx";

/** Remote desktops (RDP, VNC): a screen through the tunnel, no database features. */
export const isDesktop = (k: DbKind) => k === "rdp" || k === "vnc";

/** Web applications (Node-RED): their page in Skipper through the tunnel, no database features. */
export const isWeb = (k: DbKind) => k === "nodered";

export const isSql = (k: DbKind): k is Dialect => k !== "redis" && !isFiles(k) && !isBroker(k) && !isTimeseries(k) && !isDesktop(k) && !isWeb(k);

export function supports(kind: DbKind, f: Feature): boolean {
  if (kind === "redis" || isFiles(kind) || isBroker(kind) || isTimeseries(kind) || isDesktop(kind) || isWeb(kind)) return false;
  if (isNative(kind)) return f === "processes";
  return true;
}
