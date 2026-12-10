import { formatJson } from "../../lib/json";
import type { Reply } from "../../lib/api";

/** redis-cli style rendering of a reply. */
export function fmtReply(r: Reply, indent = ""): string {
  switch (r.t) {
    case "nil":
      return "(nil)";
    case "int":
      return `(integer) ${r.v}`;
    case "str":
      return r.v.hex ? `"${r.v.text}"` : JSON.stringify(r.v.text);
    case "status":
      return r.v;
    case "err":
      return `(error) ${r.v}`;
    case "double":
      return `(double) ${r.v}`;
    case "bool":
      return r.v ? "(true)" : "(false)";
    case "arr": {
      if (r.v.length === 0) return "(empty array)";
      const w = String(r.v.length).length;
      return r.v
        .map((x, i) => {
          const prefix = `${String(i + 1).padStart(w)}) `;
          const pad = indent + " ".repeat(prefix.length);
          return (i === 0 ? "" : indent) + prefix + fmtReply(x, pad);
        })
        .join("\n");
    }
    case "map": {
      if (r.v.length === 0) return "(empty hash)";
      const w = String(r.v.length).length;
      return r.v
        .map(([k, v], i) => {
          const prefix = `${String(i + 1).padStart(w)}# `;
          const pad = indent + " ".repeat(prefix.length);
          return (i === 0 ? "" : indent) + prefix + fmtReply(k, pad) + " => " + fmtReply(v, pad);
        })
        .join("\n");
    }
  }
}

export function fmtTtl(ms: number): string {
  if (ms === -1) return "∞";
  if (ms < 0) return "scaduta";
  let s = Math.round(ms / 1000);
  const d = Math.floor(s / 86400);
  s -= d * 86400;
  const h = Math.floor(s / 3600);
  s -= h * 3600;
  const m = Math.floor(s / 60);
  s -= m * 60;
  if (d) return `${d}g ${h}h`;
  if (h) return `${h}h ${m}m`;
  if (m) return `${m}m ${s}s`;
  return `${s}s`;
}

export function fmtBytes(n: number | null | undefined): string {
  if (n == null) return "—";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(i ? 1 : 0)} ${u[i]}`;
}

export const TYPE_COLORS: Record<string, string> = {
  string: "bg-sky-100 text-sky-800 dark:bg-sky-950 dark:text-sky-300",
  hash: "bg-violet-100 text-violet-800 dark:bg-violet-950 dark:text-violet-300",
  list: "bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300",
  set: "bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300",
  zset: "bg-orange-100 text-orange-800 dark:bg-orange-950 dark:text-orange-300",
  stream: "bg-pink-100 text-pink-800 dark:bg-pink-950 dark:text-pink-300",
};

/** Pretty-prints JSON values without re-serialising numbers; null when not JSON. */
export function prettyJson(text: string): string | null {
  return formatJson(text);
}

/** Parses INFO output into sections of key/value pairs. */
export function parseInfo(info: string): { section: string; items: [string, string][] }[] {
  const out: { section: string; items: [string, string][] }[] = [];
  for (const raw of info.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line) continue;
    if (line.startsWith("#")) {
      out.push({ section: line.slice(1).trim(), items: [] });
      continue;
    }
    const i = line.indexOf(":");
    if (i < 0) continue;
    if (!out.length) out.push({ section: "Info", items: [] });
    out[out.length - 1].items.push([line.slice(0, i), line.slice(i + 1)]);
  }
  return out;
}

/** Commands that deserve a confirmation on production. */
export function dangerousRedis(line: string): string | null {
  const w = line.trim().split(/\s+/).map((x) => x.toUpperCase());
  const c = w[0] ?? "";
  if (c === "FLUSHALL" || c === "FLUSHDB") return `${c} cancella tutte le chiavi.`;
  if (c === "KEYS") return "KEYS blocca il server finché non ha scandito tutte le chiavi: su istanze grandi usa la scheda Chiavi (SCAN).";
  if (["DEL", "UNLINK", "RENAME", "EXPIRE", "PEXPIRE", "SET", "HDEL", "SREM", "ZREM", "LREM", "LTRIM", "XDEL", "XTRIM"].includes(c))
    return `${c} modifica i dati.`;
  if (c === "CONFIG" && w[1] === "SET") return "CONFIG SET cambia la configurazione del server.";
  if (c === "CONFIG" && w[1] === "RESETSTAT") return "CONFIG RESETSTAT azzera le statistiche.";
  if (c === "SHUTDOWN" || c === "DEBUG" || c === "SCRIPT" || c === "FUNCTION" || c === "SWAPDB" || c === "MIGRATE" || c === "MOVE")
    return `${c} è un comando amministrativo.`;
  if (c === "CLIENT" && w[1] === "KILL") return "CLIENT KILL disconnette dei client.";
  return null;
}
