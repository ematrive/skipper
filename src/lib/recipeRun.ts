/**
 * Where each call of a recipe goes and whether a box may run on its own: the pure part of the box
 * runner (src/features/boards/BoxGrid.tsx), tested by scripts/tests/recipeRun.test.ts. A call is
 * one of Skipper's read-only tools (`worklog_hours`, `news_read`, `news_categories`: `SKIPPER_BOX_TOOLS`), a GET of the personal API collection (checked again by the backend,
 * `board_api_call`), or a tool of an MCP server: the page's (`server` "") or the one it names.
 * No runtime imports: the node tests import this file.
 */
import type { RecipeCall, RowAction } from "./recipe";

/** What the runner needs to know of an MCP server and its tools. */
export interface RunServer {
  id: string;
  name: string;
  kind: string;
  enabled: boolean;
  defaultPerm?: string;
  perms?: Record<string, string>;
}
export interface RunTool {
  name: string;
  annotations?: { readOnlyHint?: boolean };
}
/** Where boxes run: the servers (switched on), their tools once loaded, and the page's server, if any. */
export interface RunCtx {
  servers: RunServer[];
  tools: Record<string, RunTool[] | undefined>;
  page?: RunServer;
}

export type Source = { kind: "skipper" } | { kind: "api" } | { kind: "mcp"; server: RunServer } | { kind: "missing"; server: string };

/** The source of a call: on a page, any `server` but "skipper" is the page's server. */
export function sourceOf(c: Pick<RecipeCall, "server" | "api">, ctx: RunCtx): Source {
  if (c.api) return { kind: "api" };
  if (c.server === "skipper") return { kind: "skipper" };
  // On a server's page every other call goes to that server, whatever it names (as before the personal dashboards).
  if (ctx.page) return { kind: "mcp", server: ctx.page };
  const id = c.server ?? "";
  const server = ctx.servers.find((s) => s.id === id);
  return server ? { kind: "mcp", server } : { kind: "missing", server: id };
}

/** The server of a row action: the one it names, else the page's. */
export const actionServer = (a: RowAction, ctx: RunCtx): RunServer | undefined => (a.server ? ctx.servers.find((s) => s.id === a.server) : ctx.page);

/** A tool's permission on a server (same rule as the backend's `McpServer::perm`). */
export const permOf = (s: RunServer, tool: string): "allow" | "ask" | "deny" => {
  const p = s.perms?.[tool];
  if (p === "allow" || p === "ask" || p === "deny") return p;
  return s.defaultPerm === "ask" ? "ask" : "allow";
};

/** The MCP servers a recipe calls (their tools must be loaded before it runs). */
export function serversOf(calls: RecipeCall[], ctx: RunCtx): RunServer[] {
  const out: RunServer[] = [];
  for (const c of calls) {
    const s = sourceOf(c, ctx);
    if (s.kind === "mcp" && !out.some((x) => x.id === s.server.id)) out.push(s.server);
  }
  return out;
}

/** Every MCP server of the recipe has its tools loaded (a missing server counts as ready: it fails when run). */
export const toolsReady = (calls: RecipeCall[], ctx: RunCtx) => serversOf(calls, ctx).every((s) => ctx.tools[s.id] !== undefined);

/**
 * The box runs on its own (when shown, every few minutes, with «Aggiorna»): every call just reads.
 * Skipper's tools and API GETs always do; an MCP tool when it says it is read-only and is
 * allowed freely; a server that is missing, off or not http never does.
 */
export function autoOk(calls: RecipeCall[], ctx: RunCtx): boolean {
  if (!toolsReady(calls, ctx)) return false;
  return calls.every((c) => {
    const s = sourceOf(c, ctx);
    if (s.kind === "skipper" || s.kind === "api") return true;
    if (s.kind === "missing" || !s.server.enabled || s.server.kind !== "http") return false;
    const tool = ctx.tools[s.server.id]?.find((t) => t.name === c.tool);
    return !!tool?.annotations?.readOnlyHint && permOf(s.server, c.tool ?? "") === "allow";
  });
}

/** One line per call, for «Mostra la ricetta»: `server: tool {args}` or `API: request`. */
export function describeCalls(calls: RecipeCall[], ctx: RunCtx, requestName: (id: string) => string = (id) => id): string[] {
  return calls.map((c) => {
    if (c.api) {
      const q = { ...(c.api.query ?? {}), ...(c.api.pathParams ?? {}) };
      return `• API: ${requestName(c.api.request)}${Object.keys(q).length ? ` ${JSON.stringify(q)}` : ""}`;
    }
    const s = sourceOf(c, ctx);
    const who = s.kind === "skipper" ? "Skipper" : s.kind === "mcp" ? s.server.name : s.kind === "missing" && s.server ? s.server : "?";
    return `• ${ctx.page && !c.server ? "" : `${who}: `}${c.tool} ${JSON.stringify(c.args ?? {})}`;
  });
}
