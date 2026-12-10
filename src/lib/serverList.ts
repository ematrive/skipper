/**
 * The list of servers in the sidebar, as the user wants it: workspaces in their order (chosen by
 * dragging) and hidden ones, servers by name, by last use or by hand, compact rows, what each row
 * shows and one filter. Saved in Impostazioni (`sidebarServers`); no dependencies (tests import it).
 */

export type ServerSort = "name" | "recent" | "manual";
/** What the list shows: everything, or only the production / connected / alerting servers, or a tag. */
export type ServerFilter = { kind: "prod" } | { kind: "open" } | { kind: "alert" } | { kind: "tag"; tag: string };
export interface RowBits {
  /** The kind of a resource (MySQL, Redis…). */
  kind: boolean;
  /** How many resources a closed server has. */
  count: boolean;
  /** «Condiviso con il team». */
  team: boolean;
  /** «Sola lettura». */
  lock: boolean;
}

export interface ServerListPrefs {
  /** Workspaces moved by hand, in order; the others after them, by name. */
  groupOrder: string[];
  hiddenGroups: string[];
  /** Hidden workspaces shown anyway (dimmed). */
  showHidden: boolean;
  sort: ServerSort;
  /** Server ids in their order, for `sort: "manual"` (the missing ones after, by name). */
  serverOrder: string[];
  compact: boolean;
  row: RowBits;
  filter: ServerFilter | null;
}

export const DEFAULT_PREFS: ServerListPrefs = {
  groupOrder: [],
  hiddenGroups: [],
  showHidden: false,
  sort: "name",
  serverOrder: [],
  compact: false,
  row: { kind: true, count: true, team: true, lock: true },
  filter: null,
};

/** The name of the servers without a workspace. */
export const NO_GROUP = "Senza workspace";

const strings = (v: unknown) => (Array.isArray(v) ? v.filter((x, i, a): x is string => typeof x === "string" && x !== "" && a.indexOf(x) === i) : []);

/** Saved preferences made whole (missing or wrong values: the defaults). */
export function normalizePrefs(saved: Partial<ServerListPrefs> | null | undefined): ServerListPrefs {
  const s = saved && typeof saved === "object" ? saved : {};
  const row = (s.row && typeof s.row === "object" ? s.row : {}) as Partial<RowBits>;
  const f = s.filter as ServerFilter | null | undefined;
  const filter: ServerFilter | null =
    f && (f.kind === "prod" || f.kind === "open" || f.kind === "alert") ? { kind: f.kind } : f?.kind === "tag" && typeof f.tag === "string" && f.tag ? { kind: "tag", tag: f.tag } : null;
  const bit = (k: keyof RowBits) => (typeof row[k] === "boolean" ? row[k]! : DEFAULT_PREFS.row[k]);
  return {
    groupOrder: strings(s.groupOrder),
    hiddenGroups: strings(s.hiddenGroups),
    showHidden: s.showHidden === true,
    sort: s.sort === "recent" || s.sort === "manual" ? s.sort : "name",
    serverOrder: strings(s.serverOrder),
    compact: s.compact === true,
    row: { kind: bit("kind"), count: bit("count"), team: bit("team"), lock: bit("lock") },
    filter,
  };
}

const byName = (a: string, b: string) => a.localeCompare(b, "it", { numeric: true, sensitivity: "base" });

/** Workspace names in their order: those moved by hand first, the others by name («Senza workspace» first among those, as before). */
export function orderGroups(names: string[], prefs: ServerListPrefs): string[] {
  const set = new Set(names);
  const manual = prefs.groupOrder.filter((g) => set.has(g));
  const rest = names.filter((g) => !manual.includes(g)).sort((a, b) => Number(b === NO_GROUP) - Number(a === NO_GROUP) || byName(a, b));
  return [...manual, ...rest];
}

/**
 * Moves workspace `name` just before `before` (or last with null), within the order shown
 * (`shown`, as orderGroups gives it): the whole order is saved from then on.
 */
export function placeGroupName(prefs: ServerListPrefs, shown: string[], name: string, before: string | null): ServerListPrefs {
  if (name === before || !shown.includes(name) || (before && !shown.includes(before))) return prefs;
  const rest = shown.filter((g) => g !== name);
  const j = before ? rest.indexOf(before) : rest.length;
  rest.splice(j, 0, name);
  // Workspaces saved before but not shown now (e.g. no server matches the search) stay at the end.
  const order = [...rest, ...prefs.groupOrder.filter((g) => !rest.includes(g))];
  return order.join("\n") === prefs.groupOrder.join("\n") ? prefs : { ...prefs, groupOrder: order };
}

/** The servers of one workspace in the order chosen. `recent`: ids of servers and resources, most recent first. */
export function orderServers<S extends { id: string; name: string }>(list: S[], prefs: ServerListPrefs, recent: string[] = [], resourcesOf: (id: string) => string[] = () => []): S[] {
  const out = [...list];
  if (prefs.sort === "manual") {
    const pos = (s: S) => {
      const i = prefs.serverOrder.indexOf(s.id);
      return i < 0 ? Infinity : i;
    };
    return out.sort((a, b) => pos(a) - pos(b) || byName(a.name, b.name));
  }
  if (prefs.sort === "recent") {
    const rank = (s: S) => {
      const ids = [s.id, ...resourcesOf(s.id)];
      const i = recent.findIndex((r) => ids.includes(r));
      return i < 0 ? Infinity : i;
    };
    return out.sort((a, b) => rank(a) - rank(b) || byName(a.name, b.name));
  }
  return out.sort((a, b) => byName(a.name, b.name));
}

/** Moves server `id` just before `before` (or last with null) among `shown` (its workspace, in the order shown). */
export function placeServer(prefs: ServerListPrefs, shown: string[], id: string, before: string | null): ServerListPrefs {
  if (id === before || !shown.includes(id) || (before && !shown.includes(before))) return prefs;
  const rest = shown.filter((x) => x !== id);
  rest.splice(before ? rest.indexOf(before) : rest.length, 0, id);
  // The workspace's servers take the place of the first of them in the saved order; the others stay.
  const others = prefs.serverOrder.filter((x) => !shown.includes(x));
  const first = prefs.serverOrder.findIndex((x) => shown.includes(x));
  const at = first < 0 ? others.length : prefs.serverOrder.slice(0, first).filter((x) => !shown.includes(x)).length;
  const order = [...others.slice(0, at), ...rest, ...others.slice(at)];
  return order.join("\n") === prefs.serverOrder.join("\n") ? prefs : { ...prefs, serverOrder: order };
}

/** Whether a workspace is shown: not hidden, or hidden ones shown, or searching. */
export const groupShown = (prefs: ServerListPrefs, name: string, searching: boolean) => searching || prefs.showHidden || !prefs.hiddenGroups.includes(name);

export function toggleHiddenGroup(prefs: ServerListPrefs, name: string): ServerListPrefs {
  const on = prefs.hiddenGroups.includes(name);
  return { ...prefs, hiddenGroups: on ? prefs.hiddenGroups.filter((g) => g !== name) : [...prefs.hiddenGroups, name] };
}

/** What a server needs to be judged by the filter. */
export interface FilterFacts {
  production: boolean;
  open: boolean;
  alert: boolean;
  tags: string[];
}

export function passesFilter(f: ServerFilter | null, s: FilterFacts): boolean {
  if (!f) return true;
  if (f.kind === "prod") return s.production;
  if (f.kind === "open") return s.open;
  if (f.kind === "alert") return s.alert;
  return s.tags.includes(f.tag);
}

export function filterLabel(f: ServerFilter): string {
  return f.kind === "prod" ? "Solo produzione" : f.kind === "open" ? "Solo connessi" : f.kind === "alert" ? "Solo con avvisi" : `Tag «${f.tag}»`;
}
