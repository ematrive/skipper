/**
 * Order of the tools at the top of the sidebar and of their folders, chosen by dragging: the tools
 * always visible (`top`), then the folders (`groups`, «Pagine web» is the folder `web`, its pages
 * are its own). Saved in Impostazioni (`sidebarLayout`); no dependencies (tests import it).
 */

export interface SidebarFolder {
  id: string;
  tools: string[];
  /** Name chosen by the user (also for the default folders); none = the default name. */
  label?: string;
  /** Icon key (see the sidebar's FOLDER_ICONS); none = no icon. */
  icon?: string;
  /** Made by the user (id `f:…`): it can be deleted. */
  custom?: boolean;
}

/** What a shortcut of the user opens. */
export type Shortcut =
  /** Anything the «Fissati» can hold (a resource, `server#section`, Questo Mac, a web page, a tool, a dashboard). */
  | { kind: "pane"; target: string }
  /** A saved query, opened in the editor of `connId` (not run). */
  | { kind: "query"; queryId: string; connId: string }
  /** A quick command, in the terminal of `serverId`. */
  | { kind: "cmd"; commandId: string; serverId: string }
  /** A page in the browser. */
  | { kind: "url"; url: string };

/** A shortcut of the user (id `s:…`), placed among the tools like one of them. */
export type SidebarItem = Shortcut & { id: string; label: string; icon?: string };

export interface SidebarLayout {
  top: string[];
  groups: SidebarFolder[];
  /** Tools and folders hidden from the sidebar (still reachable from ⌘K). */
  hidden?: string[];
  /** The user's shortcuts; their ids are in `top` or in a folder's `tools`. */
  items?: SidebarItem[];
}

export const DEFAULT_LAYOUT: SidebarLayout = {
  top: ["home", "assistance", "local", "dashboard", "passwords", "notes", "prompts", "news", "projects"],
  groups: [
    { id: "multi", tools: ["multi", "multicmd"] },
    { id: "compare", tools: ["diff", "datadiff", "profiles"] },
    { id: "prod", tools: ["procedures", "prodlog"] },
    { id: "web", tools: [] },
    { id: "mcp", tools: [] },
  ],
};

/** The folder holding the pages: tools never go in it. */
export const WEB_GROUP = "web";
/** The folder of the MCP servers (Servizi MCP): tools never go in it either. */
export const MCP_GROUP = "mcp";
/** Folders with their own items instead of tools. */
export const isItemsFolder = (id: string) => id === WEB_GROUP || id === MCP_GROUP;

const clone = (l: SidebarLayout): SidebarLayout => ({
  top: [...l.top],
  groups: l.groups.map((g) => ({ ...g, tools: [...g.tools] })),
  ...(l.hidden?.length ? { hidden: [...l.hidden] } : {}),
  ...(l.items?.length ? { items: l.items.map((i) => ({ ...i })) } : {}),
});
/** Id of a shortcut of the user. */
export const isShortcut = (id: string) => id.startsWith("s:");
const str = (v: unknown) => typeof v === "string" && v.trim() !== "";
/** A saved shortcut, checked (null when it cannot be used). */
function cleanItem(v: unknown): SidebarItem | null {
  if (!v || typeof v !== "object") return null;
  const i = v as Record<string, unknown>;
  if (typeof i.id !== "string" || !isShortcut(i.id)) return null;
  const label = cleanText(i.label, 60);
  if (!label) return null;
  const icon = cleanText(i.icon, 30);
  const base = { id: i.id, label, ...(icon ? { icon } : {}) };
  if (i.kind === "pane" && str(i.target)) return { ...base, kind: "pane", target: i.target as string };
  if (i.kind === "query" && str(i.queryId) && str(i.connId)) return { ...base, kind: "query", queryId: i.queryId as string, connId: i.connId as string };
  if (i.kind === "cmd" && str(i.commandId) && str(i.serverId)) return { ...base, kind: "cmd", commandId: i.commandId as string, serverId: i.serverId as string };
  if (i.kind === "url" && typeof i.url === "string" && /^https?:\/\/\S+$/i.test(i.url.trim())) return { ...base, kind: "url", url: i.url.trim() };
  return null;
}
/** An address typed by the user, as a link (https:// added), or null. */
export function cleanUrl(v: string): string | null {
  const t = v.trim();
  if (!t) return null;
  const u = /^[a-z][a-z0-9+.-]*:/i.test(t) ? t : `https://${t}`;
  try {
    const url = new URL(u);
    return url.protocol === "http:" || url.protocol === "https:" ? url.toString() : null;
  } catch {
    return null;
  }
}
const same = (a: SidebarLayout, b: SidebarLayout) => JSON.stringify(a) === JSON.stringify(b);
/** Id of a folder made by the user. */
export const isCustomFolder = (id: string) => id.startsWith("f:");
const cleanText = (v: unknown, max: number) => (typeof v === "string" ? v.trim().slice(0, max) : "");

/**
 * A saved layout made whole: unknown tools and folders out, each one once, the missing ones (a
 * new version's) back where they are by default.
 */
export function normalizeLayout(saved: SidebarLayout | null | undefined, def: SidebarLayout = DEFAULT_LAYOUT): SidebarLayout {
  if (!saved || !Array.isArray(saved.top) || !Array.isArray(saved.groups)) return clone(def);
  const items: SidebarItem[] = [];
  for (const v of Array.isArray(saved.items) ? saved.items : []) {
    const it = cleanItem(v);
    if (it && !items.some((x) => x.id === it.id)) items.push(it);
  }
  const tools = new Set([...def.top, ...def.groups.flatMap((g) => g.tools), ...items.map((i) => i.id)]);
  const groupIds = new Set(def.groups.map((g) => g.id));
  const seen = new Set<string>();
  const keep = (ids: unknown) => (Array.isArray(ids) ? ids : []).filter((id): id is string => typeof id === "string" && tools.has(id) && !seen.has(id) && !!seen.add(id));
  const out: SidebarLayout = { top: keep(saved.top), groups: [] };
  const gseen = new Set<string>();
  for (const g of saved.groups) {
    if (!g || typeof g.id !== "string" || gseen.has(g.id)) continue;
    const custom = isCustomFolder(g.id);
    if (!custom && !groupIds.has(g.id)) continue;
    gseen.add(g.id);
    const f: SidebarFolder = { id: g.id, tools: isItemsFolder(g.id) ? [] : keep(g.tools) };
    const label = cleanText(g.label, 40);
    const icon = cleanText(g.icon, 30);
    if (label) f.label = label;
    if (icon) f.icon = icon;
    if (custom) f.custom = true;
    out.groups.push(f);
  }
  // Missing folders: after the folder before them by default (or first).
  def.groups.forEach((g, i) => {
    if (gseen.has(g.id)) return;
    const prev = i > 0 ? out.groups.findIndex((x) => x.id === def.groups[i - 1].id) : -1;
    out.groups.splice(prev + 1, 0, { id: g.id, tools: [] });
  });
  // Missing tools: in their default place.
  for (const id of def.top) if (!seen.has(id)) (seen.add(id), out.top.push(id));
  for (const g of def.groups)
    for (const id of g.tools)
      if (!seen.has(id)) {
        seen.add(id);
        out.groups.find((x) => x.id === g.id)!.tools.push(id);
      }
  // Shortcuts not placed anywhere: at the end of the top.
  for (const it of items) if (!seen.has(it.id)) (seen.add(it.id), out.top.push(it.id));
  if (items.length) out.items = items;
  // Hidden: only tools and folders that exist, each once.
  const known = new Set([...tools, ...out.groups.map((g) => g.id)]);
  const hidden = (Array.isArray(saved.hidden) ? saved.hidden : []).filter((id, i, a): id is string => typeof id === "string" && known.has(id) && a.indexOf(id) === i);
  if (hidden.length) out.hidden = hidden;
  return out;
}

/** A new folder of the user, named `label`, last; its id is returned too. */
export function addFolder(l: SidebarLayout, label: string, icon = ""): [SidebarLayout, string] {
  const out = clone(l);
  let n = out.groups.length + 1;
  while (out.groups.some((g) => g.id === `f:${n}`)) n++;
  const f: SidebarFolder = { id: `f:${n}`, tools: [], label: label.trim().slice(0, 40) || "Nuova cartella", custom: true };
  if (icon) f.icon = icon;
  out.groups.push(f);
  return [out, f.id];
}

/** Name and icon of a folder (empty name: back to the default name, not for the user's folders). */
export function editFolder(l: SidebarLayout, id: string, label: string, icon: string): SidebarLayout {
  const out = clone(l);
  const g = out.groups.find((x) => x.id === id);
  if (!g) return l;
  const name = label.trim().slice(0, 40);
  if (name) g.label = name;
  else if (g.custom) return l;
  else delete g.label;
  if (icon) g.icon = icon;
  else delete g.icon;
  return same(out, l) ? l : out;
}

/** Deletes a folder of the user: its tools go to the end of the top. */
export function removeFolder(l: SidebarLayout, id: string): SidebarLayout {
  const g = l.groups.find((x) => x.id === id);
  if (!g?.custom) return l;
  const out = clone(l);
  out.top.push(...g.tools);
  out.groups = out.groups.filter((x) => x.id !== id);
  if (out.hidden) {
    out.hidden = out.hidden.filter((x) => x !== id);
    if (!out.hidden.length) delete out.hidden;
  }
  return out;
}

/** Hides (or shows again) a tool or a folder. */
export function setHidden(l: SidebarLayout, id: string, hide: boolean): SidebarLayout {
  const cur = l.hidden ?? [];
  if (cur.includes(id) === hide) return l;
  const out = clone(l);
  const next = hide ? [...cur, id] : cur.filter((x) => x !== id);
  if (next.length) out.hidden = next;
  else delete out.hidden;
  return out;
}

export const isHidden = (l: SidebarLayout, id: string) => !!l.hidden?.includes(id);

/** A new shortcut, at the end of `group` (`top` or a folder of tools); its id is returned too. */
export function addItem(l: SidebarLayout, item: Shortcut & { label: string; icon?: string }, group = "top"): [SidebarLayout, string] {
  const out = clone(l);
  let n = (out.items?.length ?? 0) + 1;
  while (out.items?.some((i) => i.id === `s:${n}`)) n++;
  const id = `s:${n}`;
  const it = cleanItem({ ...item, id });
  if (!it) return [l, ""];
  out.items = [...(out.items ?? []), it];
  const dest = group !== "top" && !isItemsFolder(group) ? out.groups.find((g) => g.id === group)?.tools : undefined;
  (dest ?? out.top).push(id);
  return [out, id];
}

/** Name and icon of a shortcut (an empty name keeps the old one). */
export function editItem(l: SidebarLayout, id: string, label: string, icon: string): SidebarLayout {
  const out = clone(l);
  const it = out.items?.find((i) => i.id === id);
  if (!it) return l;
  const name = label.trim().slice(0, 60);
  if (name) it.label = name;
  if (icon) it.icon = icon;
  else delete it.icon;
  return same(out, l) ? l : out;
}

/** Takes a shortcut out of the sidebar. */
export function removeItem(l: SidebarLayout, id: string): SidebarLayout {
  if (!l.items?.some((i) => i.id === id)) return l;
  const out = clone(l);
  out.items = out.items!.filter((i) => i.id !== id);
  if (!out.items.length) delete out.items;
  out.top = out.top.filter((x) => x !== id);
  for (const g of out.groups) g.tools = g.tools.filter((x) => x !== id);
  return out;
}

export const itemOf = (l: SidebarLayout, id: string) => l.items?.find((i) => i.id === id);

/** Where a tool is: `top` or a folder id. */
export function toolGroup(l: SidebarLayout, id: string): string | null {
  if (l.top.includes(id)) return "top";
  return l.groups.find((g) => g.tools.includes(id))?.id ?? null;
}

/**
 * Puts a tool in `group` (`top` or a folder) just before `before` (a tool of that group), or at its
 * end with null. The same layout back when nothing changes (or for the web pages' folder).
 */
export function placeTool(l: SidebarLayout, id: string, group: string, before: string | null = null): SidebarLayout {
  if (isItemsFolder(group) || id === before) return l;
  const out = clone(l);
  const list = (gid: string) => (gid === "top" ? out.top : out.groups.find((g) => g.id === gid)?.tools);
  const from = toolGroup(out, id);
  const dest = list(group);
  if (!from || !dest || (before && !dest.includes(before))) return l;
  const src = list(from)!;
  src.splice(src.indexOf(id), 1);
  const j = before ? dest.indexOf(before) : dest.length;
  dest.splice(j, 0, id);
  return same(out, l) ? l : out;
}

/** Puts a folder just before `before` (another folder), or last with null. */
export function placeGroup(l: SidebarLayout, id: string, before: string | null = null): SidebarLayout {
  const i = l.groups.findIndex((g) => g.id === id);
  if (i < 0 || id === before || (before && !l.groups.some((g) => g.id === before))) return l;
  const out = clone(l);
  const [g] = out.groups.splice(i, 1);
  const j = before ? out.groups.findIndex((x) => x.id === before) : out.groups.length;
  out.groups.splice(j, 0, g);
  return same(out, l) ? l : out;
}
