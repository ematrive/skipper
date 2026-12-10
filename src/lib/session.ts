/**
 * Work session restored at startup: connections that were open, the one shown, and for each SQL
 * workspace its schema, tabs and the text of its query tabs. localStorage, best effort.
 * Each window keeps its own (window.ts): the keys of another window end with `@<its id>`.
 */
import { isMainWindow, WINDOW_ID, WINDOW_RESTORED } from "./window";

/** The key of this window's copy of a session key. */
export const sessionKey = (k: string) => (isMainWindow() ? k : `${k}@${WINDOW_ID}`);
const APP = "connector:session";
const TABS = "connector:session:tabs:";
const ENABLED = "connector:session:restore";

export interface AppSession {
  open: string[];
  current: string | null;
}

/** A tab worth reopening (terminals and data comparisons are not). */
export type SavedTab =
  | { type: "table"; schema: string; name: string; kind: "table" | "view" }
  | { type: "ddl"; schema: string; name: string; kind: string }
  | { type: "query"; title: string; sql: string }
  | { type: "search"; schema: string }
  | { type: "queues" | "migrations"; schema: string }
  | { type: "users" | "processes" | "replica" }
  /** Before 2.0 (now tools of the server): ignored when restoring. */
  | { type: "server" | "files" };

export interface TabsSession {
  schema: string;
  tabs: SavedTab[];
  /** Index of the active tab in `tabs`. */
  active: number;
}

function read<T>(k: string): T | null {
  try {
    const v = localStorage.getItem(k);
    return v ? (JSON.parse(v) as T) : null;
  } catch {
    return null;
  }
}
function write(k: string, v: unknown) {
  try {
    if (v == null) localStorage.removeItem(k);
    else localStorage.setItem(k, JSON.stringify(v));
  } catch {
    /* storage full or unavailable */
  }
}

export function restoreEnabled(): boolean {
  return read<boolean>(ENABLED) ?? true;
}
export function setRestoreEnabled(on: boolean) {
  write(ENABLED, on);
}

export const loadAppSession = () => read<AppSession>(sessionKey(APP));

/** Page on the left at the last exit (a location key of the back stack), for «Come alla chiusura». */
const LEFT = "connector:session:left";
export const loadLeft = () => read<string>(sessionKey(LEFT));
/** This window reopens its session at startup: the main one, or another one reopened with it, with «Riapri la sessione» on. */
export const restoresSession = () => (isMainWindow() || WINDOW_RESTORED) && restoreEnabled();
export const saveLeft = (loc: string) => write(sessionKey(LEFT), loc);
export const saveAppSession = (s: AppSession) => write(sessionKey(APP), s);

/** The keys of windows no longer open nor to reopen (`@<id>` with an id not in `ids`) go away. */
export function dropOtherSessions(ids: string[]) {
  const keep = new Set(ids);
  try {
    for (let i = localStorage.length - 1; i >= 0; i--) {
      const k = localStorage.key(i);
      const m = k?.match(/^connector:(?:session|sections|right-tabs)[^@]*@(.+)$/);
      if (k && m && !keep.has(m[1])) localStorage.removeItem(k);
    }
  } catch {
    /* storage unavailable */
  }
}

export const loadTabs = (connId: string) => read<TabsSession>(sessionKey(TABS + connId));
export const saveTabs = (connId: string, s: TabsSession | null) => write(sessionKey(TABS + connId), s);

/** Opens `ids` a few at a time; resolves with the ones that failed. */
export async function reopenAll(ids: string[], open: (id: string) => Promise<unknown>, concurrency = 3): Promise<string[]> {
  const queue = [...ids];
  const failed: string[] = [];
  const worker = async () => {
    for (let id = queue.shift(); id; id = queue.shift()) {
      try {
        await open(id);
      } catch {
        failed.push(id);
      }
    }
  };
  await Promise.all(Array.from({ length: Math.min(concurrency, ids.length) }, worker));
  return failed;
}

// ---------- recently opened servers and resources (for the Home) ----------

const RECENT = "connector:recent";
export const loadRecent = () => read<string[]>(RECENT) ?? [];
/** Moves `id` (a resource or a server) to the top of the recent list (max 12). */
export function touchRecentItem(id: string) {
  const r = loadRecent();
  if (r[0] === id) return;
  write(RECENT, [id, ...r.filter((x) => x !== id)].slice(0, 12));
  window.dispatchEvent(new Event(RECENT_CHANGED));
}
/** Sent when the recent list changes («Ultimi usati» in the sidebar follows it). */
export const RECENT_CHANGED = "connector:recent-changed";

// ---------- last page of each server (its section), to go back there after a restart ----------

const SECTIONS = "connector:sections";
export const loadSections = () => read<Record<string, string>>(sessionKey(SECTIONS)) ?? {};
/** Second copies (`<id>~2`) are not saved: they open again on their own. */
export const saveSections = (s: Record<string, string>) => write(sessionKey(SECTIONS), Object.fromEntries(Object.entries(s).filter(([k]) => !k.endsWith("~2"))));

// ---------- tabs of the right side of «Affianca» ----------

const RIGHT_TABS = "connector:right-tabs";
export interface RightTabsSession {
  tabs: string[];
  cur: number;
  /** The right side put away (its tabs kept). */
  hidden?: boolean;
}
export const loadRightTabs = () => read<RightTabsSession>(sessionKey(RIGHT_TABS));
export const saveRightTabs = (s: RightTabsSession) => write(sessionKey(RIGHT_TABS), s);
