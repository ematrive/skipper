/**
 * «In corso»: what is open right now (servers' resources and tools, their SQL tabs, terminals,
 * texts and files, Questo Mac, web pages), published by each workspace while it is mounted. The
 * Home shows it as cards, ⌘K as the «Aperte» section; both jump to an item with `goOpen`.
 * The store, without React (tested by scripts/tests/openItems.test.ts); hooks in openitems.ts.
 */

/** busy: something running in a terminal; done: finished (or a notification) not seen yet;
 *  running: a query in progress; dirty: unsaved changes; connected: a connected resource. */
export type OpenStatus = "busy" | "done" | "running" | "dirty" | "connected";

export interface OpenItem {
  /** `pane|section|tab`. */
  key: string;
  /** Pane: a server id, `<id>~2` (the same server on the right), "local", `web:<id>`. */
  pane: string;
  /** Section of the pane: a resource id or a tool ("terminal", "files", "texts"…); "" for a web page. */
  section: string;
  /** Tab inside the section (a SQL tab, a terminal, a text); undefined for the section itself. */
  tab?: string;
  /** What to draw: "tool:<id>", "kind:<DbKind>", "sql:<tab type>", "terminal", "text", "file", "web". */
  icon: string;
  title: string;
  detail?: string;
  status?: OpenStatus;
  /** Tooltip / label of the status ("Ha finito", "non salvato"…). */
  statusText?: string;
  /** Last time it was in front (ms), 0 if never since it was opened. */
  lastActive: number;
  /** Brings the tab (or section) in front inside its pane. */
  focus?: () => void;
  /** Closes it (resources: disconnect; web pages: close the page). */
  close?: () => void;
  /** A section row listed only while it has tabs (a Terminale with no terminal, a resource
   *  visited but not connected). */
  onlyWithTabs?: boolean;
}

export interface PaneInfo {
  title: string;
  /** The server's colour (sidebar dot). */
  color?: string | null;
  production?: boolean;
}

export type OpenDraft = Omit<OpenItem, "key" | "pane" | "section" | "lastActive"> & { pane?: string; section?: string };

const owners = new Map<string, OpenItem[]>();
const sigs = new Map<string, string>();
const last = new Map<string, number>();
let panes: Record<string, PaneInfo> = {};
let snap: { items: OpenItem[]; panes: Record<string, PaneInfo> } = { items: [], panes };
const subs = new Set<() => void>();
export const subscribeOpen = (f: () => void) => (subs.add(f), () => void subs.delete(f));
export const openSnapshot = () => snap;

const rebuild = () => {
  snap = { items: [...owners.values()].flat().map((it) => ({ ...it, lastActive: last.get(it.key) ?? 0 })), panes };
  subs.forEach((f) => f());
};

export const openKey = (pane: string, section: string, tab?: string) => `${pane}|${section}|${tab ?? ""}`;
const sigOf = (items: OpenItem[]) => JSON.stringify(items.map((i) => [i.key, i.icon, i.title, i.detail, i.status, i.statusText, !!i.focus, !!i.close, !!i.onlyWithTabs]));

/** Replaces everything published by `owner` (one workspace instance). */
export function publishOpen(owner: string, items: OpenItem[]) {
  const sig = sigOf(items);
  const same = sigs.get(owner) === sig;
  owners.set(owner, items);
  sigs.set(owner, sig);
  // Same content: nothing to redraw (the callbacks read the publisher's latest ones at click time).
  if (!same) rebuild();
}

export function removeOpen(owner: string) {
  if (!owners.has(owner)) return;
  owners.delete(owner);
  sigs.delete(owner);
  rebuild();
}

/** The item was in front just now (cards and ⌘K put the most recent first). */
export function touchOpen(key: string) {
  const now = Date.now();
  if (now - (last.get(key) ?? 0) < 1000) return void last.set(key, now);
  last.set(key, now);
  rebuild();
}

export function setPaneInfo(pane: string, info: PaneInfo | null) {
  const cur = panes[pane];
  if (info && cur && cur.title === info.title && cur.color === info.color && cur.production === info.production) return;
  if (!info && !cur) return;
  if (info) panes = { ...panes, [pane]: info };
  else {
    const { [pane]: _, ...rest } = panes;
    panes = rest;
  }
  rebuild();
}

/** Brings `it` in front inside its pane: first its section (Questo Mac's tools), then the tab. */
export function focusOpen(it: OpenItem) {
  if (it.tab !== undefined) snap.items.find((x) => x.pane === it.pane && x.section === it.section && x.tab === undefined)?.focus?.();
  it.focus?.();
  touchOpen(it.key);
}

/** What counts as open: without the empty rows (`onlyWithTabs` and no tabs). */
export function visibleOpen(items: OpenItem[]): OpenItem[] {
  return items.filter((it) => !it.onlyWithTabs || it.tab !== undefined || items.some((t) => t.pane === it.pane && t.section === it.section && t.tab !== undefined));
}

/**
 * The open things one by one, the most recent first (⌘K «Aperte», ⌃Tab): a section with tabs is
 * listed through its tabs. `where`: pane › section, for the detail line.
 */
export function recentOpen(all: OpenItem[], paneInfo: Record<string, PaneInfo>): { it: OpenItem; where: string }[] {
  const items = visibleOpen(all);
  const hasTabs = (it: OpenItem) => items.some((t) => t.pane === it.pane && t.section === it.section && t.tab !== undefined);
  const sectionOf = (it: OpenItem) => items.find((s) => s.pane === it.pane && s.section === it.section && s.tab === undefined)?.title;
  const paneTitle = (it: OpenItem) => (it.pane.startsWith("web:") ? "Pagina web" : (paneInfo[it.pane]?.title ?? ""));
  return items
    .filter((it) => it.tab !== undefined || !hasTabs(it))
    .sort((a, b) => b.lastActive - a.lastActive)
    .map((it) => ({ it, where: [paneTitle(it), it.tab !== undefined ? sectionOf(it) : undefined].filter(Boolean).join(" › ") }));
}

/** Cards of the Home: one per pane, with its sections and their tabs, the most recent first. */
export interface OpenGroup {
  pane: string;
  info: PaneInfo;
  lastActive: number;
  sections: { item: OpenItem; tabs: OpenItem[] }[];
}

export function groupOpen(all: OpenItem[], paneInfo: Record<string, PaneInfo>): OpenGroup[] {
  const items = visibleOpen(all);
  // Web pages share one card.
  const groupOf = (pane: string) => (pane.startsWith("web:") ? "web:" : pane);
  const groups = new Map<string, OpenGroup>();
  for (const it of items) {
    const gk = groupOf(it.pane);
    let g = groups.get(gk);
    if (!g) groups.set(gk, (g = { pane: gk, info: gk === "web:" ? { title: "Pagine web" } : (paneInfo[gk] ?? { title: gk }), lastActive: 0, sections: [] }));
    g.lastActive = Math.max(g.lastActive, it.lastActive);
  }
  for (const g of groups.values()) {
    const mine = items.filter((it) => groupOf(it.pane) === g.pane);
    const secs = mine.filter((it) => it.tab === undefined);
    // Tabs whose section published no row of its own still get one.
    for (const t of mine)
      if (t.tab !== undefined && !secs.some((s) => s.pane === t.pane && s.section === t.section))
        secs.push({ ...t, tab: undefined, key: openKey(t.pane, t.section), status: undefined, statusText: undefined, detail: undefined, focus: undefined, close: undefined });
    g.sections = secs.map((s) => {
      const tabs = mine.filter((t) => t.pane === s.pane && t.section === s.section && t.tab !== undefined);
      return { item: { ...s, lastActive: Math.max(s.lastActive, ...tabs.map((t) => t.lastActive)) }, tabs };
    });
  }
  return [...groups.values()].filter((g) => g.sections.length).sort((a, b) => b.lastActive - a.lastActive);
}
