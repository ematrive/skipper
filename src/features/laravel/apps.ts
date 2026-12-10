/** The Laravel apps of a server: its default one, the others of its list, and those of its resources (they inherit the default when empty). */
import type { ConnectionConfig, LaravelAppDef } from "../../lib/api";

export interface LaravelApp {
  path: string;
  /** Short name (from the list, or the folder: «sinlog» for /home/x/sinlog/current). */
  name: string;
  /** The name, with the resource's when the app comes from a resource only. */
  label: string;
  /** Resources of this app (same path): databases and Redis with its queues and migrations. */
  resources: ConnectionConfig[];
}

type ServerApps = { appPath?: string | null; apps?: LaravelAppDef[] | null };

/** «Tutte le app» in the menus that read every app (as mcp::ALL_APPS). */
export const ALL_APPS = "*";

export const normAppPath = (p: string) => p.trim().replace(/(.)\/+$/, "$1");

/** Name of an app from its folder: the last part, skipping `current` (Deployer) and `public` (as model.rs). */
export function appNameFromPath(p: string): string {
  const parts = normAppPath(p).split("/").filter(Boolean);
  for (let i = parts.length - 1; i >= 0; i--) if (parts[i] !== "current" && parts[i] !== "public") return parts[i];
  return normAppPath(p);
}

export function laravelApps(server: ServerApps, resources: ConnectionConfig[]): LaravelApp[] {
  const out: LaravelApp[] = [];
  const add = (path: string | null | undefined, name?: string | null, from?: ConnectionConfig) => {
    const p = path?.trim() ? normAppPath(path) : "";
    if (!p) return;
    const a = out.find((x) => x.path === p);
    if (a) {
      if (from) a.resources.push(from);
      return;
    }
    const n = name?.trim() || appNameFromPath(p);
    out.push({ path: p, name: n, label: from ? `${n} (${from.name})` : n, resources: from ? [from] : [] });
  };
  add(server.appPath);
  for (const a of server.apps ?? []) add(a.path, a.name);
  for (const r of resources) add(r.appPath, null, r);
  return out;
}

/** The server has the «Laravel» section: SSH and at least one app path. */
export const hasLaravel = (server: { ssh?: unknown } & ServerApps, resources: ConnectionConfig[]) => !!server.ssh && laravelApps(server, resources).length > 0;
