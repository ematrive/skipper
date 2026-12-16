/**
 * «Pagine web»: sites kept at hand inside Skipper (Tasks, ntfy…). The list is stored by the
 * backend; each page, once opened, is a native webview over its area (see WebPageView).
 */
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { formDialog, confirmDialog } from "./dialog";
import { notify } from "./notify";
import { errMsg } from "./api";
import { isMainWindow, WINDOW_LABEL } from "./window";

export interface WebPage {
  id: string;
  name: string;
  url: string;
  /** Server it belongs to (suggested first when it is open, for Affianca). */
  serverId?: string | null;
  /** Zoom of the page (1 = 100%). */
  zoom?: number;
  /** The site's icon (`data:` address), null when the site has none we can read. */
  icon?: string | null;
  /** Opened (hidden) when Skipper starts, so that its notifications arrive. */
  startup?: boolean;
  /** The page of a resource (the editor of a Node-RED): shown only from the resource, not in the lists of pages. */
  resourceId?: string | null;
}

/** The pages listed as «Pagine web» (menu, palette, Affianca): not those of a resource. */
export const listedPages = (pages: WebPage[]) => pages.filter((p) => !p.resourceId);

/** Prefix of a web page in the panes of the side-by-side view (`web:<id>`). */
export const WEB_PREFIX = "web:";
export const webPane = (id: string) => `${WEB_PREFIX}${id}`;
export const webIdOf = (pane: string | null | undefined) => (pane?.startsWith(WEB_PREFIX) ? pane.slice(WEB_PREFIX.length) : null);

/**
 * Calls on one page run one after the other: a «hide» sent while the page is still being
 * created must not be overtaken by it (the page would stay over the interface).
 */
const chains = new Map<string, Promise<unknown>>();
function queued<T>(id: string, f: () => Promise<T>): Promise<T> {
  const next = (chains.get(id) ?? Promise.resolve()).catch(() => {}).then(f);
  chains.set(id, next);
  return next;
}

export const webApi = {
  list: () => invoke<WebPage[]>("web_page_list"),
  save: (page: Partial<WebPage>) => invoke<WebPage>("web_page_save", { page }),
  /** In the page's queue: a «show» sent as the confirm dialog closes must not recreate it after. */
  remove: (id: string) => queued(id, () => invoke<void>("web_page_delete", { id })),
  /** `viewHeight`: visible height of the interface (logical pixels), to find the title bar's gap. */
  show: (page: WebPage, b: { x: number; y: number; width: number; height: number }, zoom?: number, viewHeight?: number) =>
    queued(page.id, () => invoke<void>("web_show", { id: page.id, url: page.url, name: page.name, ...b, zoom: zoom ?? null, viewHeight: viewHeight ?? null })),
  preload: (page: WebPage) => queued(page.id, () => invoke<void>("web_preload", { id: page.id, url: page.url, name: page.name, zoom: page.zoom ?? null })),
  icon: (id: string) => invoke<string | null>("web_page_icon", { id }),
  hide: (id: string) => queued(id, () => invoke<void>("web_hide", { id })),
  close: (id: string) => queued(id, () => invoke<void>("web_close", { id })),
  action: (id: string, action: "back" | "forward" | "reload" | "home" | "zoom" | "focus", opts: { url?: string; zoom?: number } = {}) => queued(id, () => invoke<void>("web_action", { id, action, url: opts.url ?? null, zoom: opts.zoom ?? null })),
  url: (id: string) => invoke<string | null>("web_url", { id }),
};

// ---------- Shared state: the pages, their titles (unread count) ----------

interface State {
  pages: WebPage[];
  /** Title of each open page. */
  titles: Record<string, string>;
  /** Current address and loading state of each open page. */
  where: Record<string, { url: string; loading: boolean }>;
  /** Notifications received from each page since it was last looked at. */
  pings: Record<string, number>;
  /** Pages opened hidden at start («Aprila all'avvio»). */
  alive: string[];
  /** Last download of each page, shown in its toolbar (the toasts stay under the page). */
  downloads: Record<string, WebDownload>;
  /** The list has been read once (outside Tauri: never). */
  ready: boolean;
  /** Window each open page is in (it moves to the window that shows it, ⌘⇧N). */
  owners: Record<string, string>;
}
export interface WebDownload {
  name: string;
  path: string;
  url: string;
  state: "started" | "done" | "failed";
}
let state: State = { pages: [], titles: {}, where: {}, pings: {}, alive: [], downloads: {}, ready: false, owners: {} };
/** Pages on screen now (on either side of «Affianca»). */
const viewing = new Set<string>();
/** Pages on screen on the active side: their notifications are already read (an affiancata page on the other side gets the red number). */
const reading = new Set<string>();
const subs = new Set<() => void>();
const set = (s: Partial<State>) => {
  state = { ...state, ...s };
  subs.forEach((f) => f());
};

export async function reloadWebPages() {
  try {
    set({ pages: await webApi.list(), ready: true });
  } catch {
    /* outside Tauri */
    set({ ready: true });
    return;
  }
  // Icons not looked for yet (pages added before icons existed): once per session.
  for (const pg of state.pages) if (pg.icon === undefined && !iconAsked.has(pg.id)) void findIcon(pg.id);
}

const iconAsked = new Set<string>();
async function findIcon(id: string) {
  iconAsked.add(id);
  try {
    const icon = await webApi.icon(id);
    set({ pages: state.pages.map((pg) => (pg.id === id ? { ...pg, icon } : pg)) });
  } catch {
    /* no network: next session */
  }
}

/** Opens hidden the pages marked «Aprila all'avvio» (once, at start). */
async function preloadPages() {
  for (const pg of state.pages.filter((p) => p.startup)) {
    try {
      await webApi.preload(pg);
      set({ alive: [...new Set([...state.alive, pg.id])] });
    } catch {
      /* the page will open on click */
    }
  }
}

/** The page is on screen (or no longer); `read`: on the active side too, its notifications count as read. */
/** The web page in view in this window (the first one, side by side), else null. */
export const webPageInView = (): string | null => [...viewing][0] ?? null;
/** A shortcut for a page asked from Skipper (the menu's Zoom): same payload as the backend's `web:key`. */
export const WEB_KEY_EVENT = "connector:web-key";

export function viewingWebPage(id: string, on: boolean, read = on) {
  if (on) viewing.add(id);
  else viewing.delete(id);
  if (read) {
    reading.add(id);
    clearPings(id);
    readElsewhere(id);
  } else reading.delete(id);
}

/** The page's notifications are no longer counted (here). */
function clearPings(id: string) {
  if (!state.pings[id]) return;
  const { [id]: _p, ...pings } = state.pings;
  set({ pings });
}

/** Every window counts the notifications on its own: the others drop theirs when this one reads the page. */
const READ_EVENT = "web:read";
const readElsewhere = (id: string) => void emit(READ_EVENT, { id, window: WINDOW_LABEL }).catch(() => {});

/** What to show on the page's red dot: unread from its title, or its notifications not seen. */
export function badgeOf(s: State, id: string): number {
  return Math.max(unreadOf(s.titles[id]), s.pings[id] ?? 0);
}

let started = false;
function start() {
  if (started) return;
  started = true;
  // Opened at startup in the main window only (then a page moves to the window that shows it).
  void reloadWebPages().then(() => (isMainWindow() ? preloadPages() : undefined));
  void invoke<Record<string, string>>("web_owners").then((o) => o && set({ owners: { ...o, ...state.owners } }), () => {});
  void listen<{ id: string; window: string }>("web:moved", (e) => set({ owners: { ...state.owners, [e.payload.id]: e.payload.window } })).catch(() => {});
  void listen<{ id: string; title: string; body: string }>("web:notify", (e) => {
    const id = e.payload.id;
    // On screen on the active side: already read (the keyboard may be inside the page, so no focus check here).
    if (reading.has(id)) return readElsewhere(id);
    set({ pings: { ...state.pings, [id]: (state.pings[id] ?? 0) + 1 } });
  }).catch(() => {});
  void listen<{ id: string; window: string }>(READ_EVENT, (e) => e.payload.window !== WINDOW_LABEL && clearPings(e.payload.id)).catch(() => {});
  void listen<{ id: string; title: string }>("web:title", (e) => set({ titles: { ...state.titles, [e.payload.id]: e.payload.title } })).catch(() => {});
  void listen<{ id: string; url: string; loading: boolean }>("web:loaded", (e) => set({ where: { ...state.where, [e.payload.id]: { url: e.payload.url, loading: e.payload.loading } } })).catch(() => {});
  void listen<{ id: string; url: string; path: string; state: WebDownload["state"] }>("web:download", (e) => {
    const { id, url, state: st } = e.payload;
    const prev = state.downloads[id];
    const path = e.payload.path || (prev?.url === url ? prev.path : "");
    const name = path.split("/").pop() || "file";
    set({ downloads: { ...state.downloads, [id]: { name, path, url, state: st } } });
    // The page in view shows it in its toolbar; elsewhere a toast is visible (in the window that
    // has the page: not in every window).
    if (viewing.has(id) || !webPageHere(id)) return;
    if (st === "done") notify(`Scaricato ${shortPath(path)}`, "info");
    else if (st === "failed") notify(`Scaricamento di ${name} non riuscito`, "err");
  }).catch(() => {});
}

/** Page `id` is in this window (or not open yet: it will be created here). */
export const webPageHere = (id: string) => !state.owners[id] || state.owners[id] === WINDOW_LABEL;
/** Shown here by choice (a click on it): this window takes it, the native page follows. */
export function claimWebPage(id: string) {
  if (state.owners[id] !== WINDOW_LABEL) set({ owners: { ...state.owners, [id]: WINDOW_LABEL } });
}

export const shortPath = (p: string) => p.replace(/^\/(Users|home)\/[^/]+/, "~");

/** Hides the download shown in the page's toolbar. */
export function dismissDownload(id: string, url?: string) {
  if (!state.downloads[id] || (url && state.downloads[id].url !== url)) return;
  const { [id]: _d, ...downloads } = state.downloads;
  set({ downloads });
}

export function useWebPages(): State {
  start();
  return useSyncExternalStore(
    (f) => (subs.add(f), () => void subs.delete(f)),
    () => state,
  );
}

/** Pages forgotten when closed: no stale title or address. */
export function forgetWebPage(id: string) {
  const { [id]: _t, ...titles } = state.titles;
  const { [id]: _w, ...where } = state.where;
  const { [id]: _p, ...pings } = state.pings;
  const { [id]: _d, ...downloads } = state.downloads;
  set({ titles, where, pings, downloads, alive: state.alive.filter((a) => a !== id) });
}

/** Unread count from the title: «(3) WhatsApp», «(12+) …». */
export function unreadOf(title: string | undefined): number {
  const m = title?.match(/^\s*\((\d+)\+?\)/);
  return m ? Number(m[1]) : 0;
}

/** Add (no page) or edit a page; returns the saved page. */
export async function editWebPage(page: Partial<WebPage> | null, servers: { id: string; name: string }[]): Promise<WebPage | null> {
  const v = await formDialog({
    title: page?.id ? `Modifica ${page.name}` : "Nuova pagina web",
    body: "Un sito da tenere a portata di mano dentro Skipper (Tasks, ntfy…). Resta collegato tra un avvio e l'altro.",
    confirmLabel: "Salva",
    fields: [
      { name: "name", label: "Nome", value: page?.name ?? "", placeholder: "Tasks" },
      { name: "url", label: "Indirizzo", value: page?.url ?? "https://", placeholder: "https://tasks.example.com/" },
      { name: "serverId", label: "Server (facoltativo: proposta per prima affiancando quel server)", value: page?.serverId ?? "", options: [{ value: "", label: "Nessuno" }, ...[...servers].sort((a, b) => a.name.localeCompare(b.name)).map((s) => ({ value: s.id, label: s.name }))] },
      { name: "startup", label: "Aprila all'avvio di Skipper (per ricevere le sue notifiche anche senza aprirla)", value: page?.startup ? "1" : "", checkbox: true },
    ],
  });
  if (!v) return null;
  try {
    const moved = !!page?.id && (page.url ?? "").replace(/\/$/, "") !== v.url.trim().replace(/\/$/, "");
    const saved = await webApi.save({ ...page, name: v.name.trim(), url: v.url.trim(), serverId: v.serverId || null, startup: v.startup === "1", ...(moved ? { icon: undefined } : {}) });
    // A new address: the page is reopened on it.
    if (moved) {
      await webApi.close(saved.id).catch(() => {});
      forgetWebPage(saved.id);
    }
    await reloadWebPages();
    if (moved || !page?.id || saved.icon == null) void findIcon(saved.id);
    // «Aprila all'avvio» just ticked: opened now too.
    if (saved.startup && !state.alive.includes(saved.id)) {
      void webApi
        .preload(saved)
        .then(() => set({ alive: [...new Set([...state.alive, saved.id])] }))
        .catch(() => {});
    }
    return saved;
  } catch (e) {
    notify(errMsg(e), "err");
    return null;
  }
}

export async function deleteWebPage(page: WebPage): Promise<boolean> {
  const ok = await confirmDialog({ title: `Eliminare ${page.name}?`, body: "La pagina sparisce dall'elenco. Il sito non viene toccato.", confirmLabel: "Elimina", danger: true });
  if (!ok) return false;
  try {
    await webApi.remove(page.id);
    forgetWebPage(page.id);
    await reloadWebPages();
    // Anything that slipped in meanwhile (the page placed again while the list reloaded) is closed:
    // a deleted page must not live on hidden, sending notifications.
    void webApi.close(page.id).catch(() => {});
    return true;
  } catch (e) {
    notify(errMsg(e), "err");
    return false;
  }
}

// ---------- Where the visible pages are (CSS pixels of the interface) ----------

type Rect = { l: number; t: number; r: number; b: number };
const rects = new Map<string, Rect>();
const rectSubs = new Set<() => void>();

/** Called by WebPageView when it places (rect) or hides (null) a page. */
export function setPageRect(id: string, r: Rect | null) {
  const old = rects.get(id);
  if (!r && !old) return;
  if (r && old && old.l === r.l && old.t === r.t && old.r === r.r && old.b === r.b) return;
  if (r) rects.set(id, r);
  else rects.delete(id);
  rectSubs.forEach((f) => f());
}

/**
 * Where a floating box `w`×`h` in a bottom corner can stay visible: "right" (bottom right free),
 * "left:<width>" (bottom right under a page, the left free for at least `minW`: the box takes the
 * width there), "over" (no room: the box hides the pages like a dialog does).
 */
const floatSide = (w: number, h: number, minW: number): string => {
  const W = window.innerWidth;
  const H = window.innerHeight;
  const band = [...rects.values()].filter((r) => r.b > H - h && r.t < H && r.r > 0 && r.l < W);
  if (!band.some((r) => r.r > W - w - 16)) return "right";
  const free = Math.min(...band.map((r) => r.l)) - 32;
  return free >= minW ? `left:${Math.floor(Math.min(w, free))}` : "over";
};

/**
 * The floating messages and the Brave badge do not hide pages (they would flicker): with a page
 * in the bottom-right corner (side by side on the right) they move to the left, or, without room
 * there, they cover the page as a dialog would.
 */
export function useFloatSide(w: number, h: number, minW: number): { side: "right" } | { side: "left"; width: number } | { side: "over" } {
  const v = useSyncExternalStore(
    (f) => {
      rectSubs.add(f);
      window.addEventListener("resize", f);
      return () => {
        rectSubs.delete(f);
        window.removeEventListener("resize", f);
      };
    },
    () => floatSide(w, h, minW),
    () => "right",
  );
  if (v === "right" || v === "over") return { side: v };
  return { side: "left", width: Number(v.slice(5)) };
}
