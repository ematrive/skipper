/**
 * What Skipper shows at startup (Impostazioni → Avvio e comportamento → All'avvio mostra):
 * - `last`: the page on the left and the tabs on the right as they were at the last exit;
 * - `home`: the Home on the left, the right tabs as they were (shown when a server opens);
 * - `layout`: a chosen arrangement, taken from the current one («Usa la disposizione attuale»).
 *
 * The left page is a location key of the back stack (`ws\t<server>\t<section>`, `tool\t<name>`,
 * `web\t<id>`); the right tabs are pane ids (see rightTabs.ts). No runtime imports: settings.ts
 * uses `migrateStartup` and the node tests import this file.
 */

export type StartupMode = "last" | "home" | "layout";

export interface StartupLayout {
  /** Left page (location key). */
  left: string;
  /** Right tabs, in order. */
  right: string[];
  /** Index of the right tab in front. */
  cur: number;
  /** Section of each server pane (left server, right tabs). */
  sections: Record<string, string>;
}

/** Pages that are not a place to start from: the left page stays the one before them. */
export const capturable = (loc: string | null | undefined): loc is string => !!loc && loc !== "tool\tsettings" && loc !== "tool\thelp";

/** The old `startup: "dashboard"` becomes a chosen layout with the Dashboard on the left. */
export function migrateStartup<T extends { startup?: unknown; startupLayout?: StartupLayout | null }>(v: T): T {
  if (v.startup !== "dashboard") return v;
  return { ...v, startup: "layout", startupLayout: v.startupLayout ?? { left: "tool\tdashboard", right: [], cur: 0, sections: {} } };
}

const serverOfPane = (pane: string) => (pane === "local" || pane.startsWith("web:") || pane.startsWith("tool:") || pane.startsWith("board:") ? null : pane.replace(/~2$/, ""));

/** The arrangement on screen, kept only with what a startup needs (sections of the panes shown). */
export function captureLayout(left: string, right: string[], cur: number, sections: Record<string, string>): StartupLayout {
  const panes = new Set(right.filter((t) => serverOfPane(t)));
  const [kind, id, sec] = left.split("\t");
  const keep: Record<string, string> = {};
  for (const p of panes) if (sections[p]) keep[p] = sections[p];
  if (kind === "ws" && id && sec) keep[id] = sec;
  return { left, right: [...right], cur: Math.min(Math.max(cur, 0), Math.max(right.length - 1, 0)), sections: keep };
}

export interface Known {
  server: (id: string) => boolean;
  web: (id: string) => boolean;
}

/** Without what no longer exists (a deleted server or web page); the tab in front follows. */
export function cleanLayout(l: StartupLayout, known: Known): StartupLayout {
  const ok = (pane: string) => {
    if (pane.startsWith("web:")) return known.web(pane.slice(4));
    const sid = serverOfPane(pane);
    return !sid || known.server(sid);
  };
  const front = l.right[l.cur];
  const right = l.right.filter(ok);
  const [kind, id] = l.left.split("\t");
  const leftOk = kind === "ws" ? known.server(id) : kind === "web" ? known.web(id) : kind === "tool";
  const i = front ? right.indexOf(front) : -1;
  return { ...l, left: leftOk ? l.left : "tool\thome", right, cur: i >= 0 ? i : 0 };
}

/** Moves right tab `i` by `by` places (the one in front stays in front). */
export function moveTab(l: StartupLayout, i: number, by: number): StartupLayout {
  const j = i + by;
  if (i < 0 || j < 0 || i >= l.right.length || j >= l.right.length) return l;
  const front = l.right[l.cur];
  const right = [...l.right];
  [right[i], right[j]] = [right[j], right[i]];
  return { ...l, right, cur: right.indexOf(front) };
}

/** Takes away right tab `i`. */
export function removeTab(l: StartupLayout, i: number): StartupLayout {
  const front = l.right[l.cur];
  const right = l.right.filter((_, k) => k !== i);
  const sections = { ...l.sections };
  const gone = l.right[i];
  const [kind, id] = l.left.split("\t");
  if (gone && !(kind === "ws" && id === gone)) delete sections[gone];
  const c = right.indexOf(front);
  return { ...l, right, cur: c >= 0 ? c : 0, sections };
}

/** Resources a layout shows (sections that are not a server tool page): connected at startup. */
export function layoutResources(l: StartupLayout, isResource: (id: string) => boolean): string[] {
  return [...new Set(Object.values(l.sections).filter(isResource))];
}

// ---------- the arrangement on screen, published by App for «Usa la disposizione attuale» ----------

export interface Current {
  left: string;
  right: string[];
  cur: number;
  sections: Record<string, string>;
}
let current: Current | null = null;
const subs = new Set<() => void>();
export function setCurrentLayout(c: Current) {
  current = c;
  subs.forEach((f) => f());
}
export const currentLayout = () => current;
export function subscribeCurrent(f: () => void) {
  subs.add(f);
  return () => void subs.delete(f);
}
