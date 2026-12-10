/**
 * A «Pagina web»: toolbar plus the area where the native webview of the page is placed. The
 * webview is drawn by macOS above the interface, so it is moved to follow this area and hidden
 * whenever it would cover something of Skipper (a menu, a dialog, ⌘K), when the area is not
 * shown, and while Skipper is locked.
 */
import { useEffect, useRef, useState, type MouseEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import { ArrowLeft, ArrowRight, Columns2, Download, ExternalLink, Home, KeyRound, Loader2, MoreHorizontal, RotateCw, X } from "lucide-react";
import { useActive, useActiveSide } from "../../lib/active";
import { useLocked } from "../lock/LockScreen";
import { appZoom } from "../../lib/gestures";
import { WEB_KEY_EVENT, claimWebPage, dismissDownload, editWebPage, deleteWebPage, forgetWebPage, reloadWebPages, setPageRect, shortPath, useWebPages, viewingWebPage, webApi, type WebDownload, type WebPage } from "../../lib/webpages";
import { WINDOW_LABEL } from "../../lib/window";
import { WebIcon } from "./WebIcon";
import { notify } from "../../lib/notify";
import { errMsg } from "../../lib/api";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { HelpButton } from "../help/HelpButton";
import { dismissCaptured, fillLogin, openPasswords, pwApi, saveCaptured, usePasswords, type Login } from "../../lib/passwords";
import { PinBar } from "../pins/pins";

type Bounds = { x: number; y: number; width: number; height: number };

/** Why the page is hidden: something over it (dialog, menu…), or a panel on the right that leaves no room. */
type Hidden = "over" | "panel";

/**
 * Where the page can be drawn: the area minus a side panel docked on the right (chat), or why
 * not when something of Skipper floats over it (dialog, menu, palette) and the page must hide.
 */
function visibleBounds(el: HTMLElement): Bounds | Hidden {
  const r = el.getBoundingClientRect();
  if (r.width < 2 || r.height < 2) return "over";
  let right = r.right;
  // .cm-tooltip: the editors' popups (SQL completion…) are fixed by an inline style, not the class.
  for (const o of document.querySelectorAll<HTMLElement>(".fixed, [data-overlay], .cm-tooltip")) {
    if (o.closest("[data-overlay-ignore]") || o.classList.contains("pointer-events-none")) continue;
    const b = o.getBoundingClientRect();
    if (b.width < 1 || b.height < 1 || b.right <= r.left || b.left >= right || b.bottom <= r.top || b.top >= r.bottom) continue;
    // A panel docked on the right for (about) the whole height (the Assistente, the Claude Code
    // procedures that start a bit lower and end above the bars): the page gets narrower.
    if (b.top <= r.top + 64 && b.bottom >= r.bottom - 48 && b.right >= r.right - 1) {
      // Less than 120 px left of the page: hidden, saying why.
      if (b.left <= r.left + 120) return "panel";
      right = Math.min(right, b.left);
      continue;
    }
    return "over";
  }
  // CSS pixels of the interface → logical pixels of the window (the interface can be zoomed).
  const z = appZoom();
  return { x: r.left * z, y: r.top * z, width: (right - r.left) * z, height: r.height * z };
}

const ZOOMS = [0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];

export function WebPageView(p: {
  page: WebPage;
  servers: { id: string; name: string }[];
  compact?: boolean;
  onSplit?: (e: MouseEvent) => void;
  onCloseSplit?: () => void;
  /** «Chiudi pagina»: the page is closed and its memory freed. */
  onClosed: () => void;
}) {
  const { page } = p;
  const active = useActive();
  /** On the side of «Affianca» that is not the active one the page is on screen but not read. */
  const sideActive = useActiveSide();
  const locked = useLocked();
  const area = useRef<HTMLDivElement>(null);
  const [error, setError] = useState<string | null>(null);
  const [covered, setCovered] = useState(false);
  /** Covered by a panel docked on the right (chat) that leaves it no room. */
  const [byPanel, setByPanel] = useState(false);
  /** Shown under the native page until it answers: visible only if the page does not appear. */
  const [status, setStatus] = useState("Apro la pagina…");
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const { where, titles, downloads, owners } = useWebPages();
  /** The page moved to another window of Skipper (⌘⇧N): here a note, until it comes back. */
  const elsewhere = !!owners[page.id] && owners[page.id] !== WINDOW_LABEL;
  const download = downloads[page.id];
  const pw = usePasswords();
  const fits = pw.available[page.id] ?? [];
  const captured = pw.captured[page.id];
  const here = where[page.id];
  const zoom = page.zoom ?? 1;
  const latest = useRef({ page, zoom });
  latest.current = { page, zoom };

  // Place / hide the native page. Runs on resize, on any change of the interface (a dialog that
  // opens, the sidebar that folds) and on scroll, at most once a frame.
  const show = active && !locked && !error && !elsewhere;
  useEffect(() => {
    const id = page.id;
    if (!show) {
      setPageRect(id, null);
      void webApi.hide(id).catch(() => {});
      return;
    }
    let frame = 0;
    let last = "";
    const place = () => {
      frame = 0;
      const el = area.current;
      let b: Bounds | null = null;
      let why: Hidden = "over";
      try {
        const v = el ? visibleBounds(el) : "over";
        if (typeof v === "string") why = v;
        else b = v;
      } catch (e) {
        setStatus(`Errore nel posizionare la pagina: ${errMsg(e)}`);
        return;
      }
      const key = b ? `${Math.round(b.x)},${Math.round(b.y)},${Math.round(b.width)},${Math.round(b.height)}` : `hidden:${why}`;
      if (key === last) return;
      last = key;
      setCovered(!b);
      setByPanel(!b && why === "panel");
      // Covered (b null) it keeps its place: the messages that moved away from it, or that hide it
      // for lack of room, must not jump back and forth.
      const zi = appZoom();
      if (b) setPageRect(id, { l: b.x / zi, t: b.y / zi, r: (b.x + b.width) / zi, b: (b.y + b.height) / zi });
      const { page: pg, zoom: z } = latest.current;
      if (!b) void webApi.hide(id).catch(() => {});
      else {
        const slow = setTimeout(() => setStatus("La pagina non risponde: Skipper non riesce a crearla."), 8000);
        void webApi
          .show(pg, b, z, window.innerHeight * appZoom())
          .then(() => setStatus(""))
          .catch((e) => setError(errMsg(e)))
          .finally(() => clearTimeout(slow));
      }
    };
    const schedule = () => {
      if (!frame) frame = requestAnimationFrame(place);
    };
    place();
    const ro = new ResizeObserver(schedule);
    if (area.current) ro.observe(area.current);
    const mo = new MutationObserver(schedule);
    mo.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "style"] });
    window.addEventListener("resize", schedule);
    return () => {
      if (frame) cancelAnimationFrame(frame);
      ro.disconnect();
      mo.disconnect();
      window.removeEventListener("resize", schedule);
      setPageRect(id, null);
      void webApi.hide(id).catch(() => {});
    };
    // A new address (edited page): the effect runs again and the page is created anew.
  }, [show, page.id, page.url]);

  // Covered by a dialog or a menu it is not in view, on the inactive side of «Affianca» it is not read:
  // its notifications get the red number (on the sidebar and on its tab on the right).
  useEffect(() => {
    viewingWebPage(page.id, show && !covered, show && !covered && sideActive);
    return () => viewingWebPage(page.id, false);
  }, [show, covered, sideActive, page.id]);

  const setZoom = (z: number) => {
    const v = Math.round(Math.min(2, Math.max(0.5, z)) * 100) / 100;
    void webApi.action(page.id, "zoom", { zoom: v }).catch(() => {});
    void webApi.save({ ...page, zoom: v }).then(reloadWebPages, () => {});
    notify(`${page.name}: zoom ${Math.round(v * 100)}%`, "info", { key: `web-zoom-${page.id}` });
  };
  const step = (dir: 1 | -1) => {
    const i = ZOOMS.findIndex((z) => z >= zoom - 0.001);
    setZoom(ZOOMS[Math.max(0, Math.min(ZOOMS.length - 1, (i < 0 ? ZOOMS.length - 1 : i) + dir))]);
  };
  // Zoom shortcuts typed inside the page (⌘+ ⌘− ⌘0), only for the page in front.
  // ⌘L: the address the page is on (from Rust: the page may have moved without telling us).
  const copyUrl = () =>
    void webApi
      .url(page.id)
      .then((u) => u ?? page.url)
      .then((u) => import("@tauri-apps/plugin-clipboard-manager").then((c) => c.writeText(u)))
      .then(() => notify("Indirizzo copiato", "info", { key: "web-url" }))
      .catch((e) => notify(errMsg(e), "err"));
  const stepRef = useRef({ step, setZoom, active, copyUrl, elsewhere });
  stepRef.current = { step, setZoom, active, copyUrl, elsewhere };
  useEffect(() => {
    const onKey = (k: { id: string; key: string }) => {
      if (k.id !== page.id || !stepRef.current.active || stepRef.current.elsewhere) return;
      if (k.key === "zoom-in") stepRef.current.step(1);
      else if (k.key === "zoom-out") stepRef.current.step(-1);
      else if (k.key === "zoom-reset") stepRef.current.setZoom(1);
      else if (k.key === "l") stepRef.current.copyUrl();
    };
    const un = listen<{ id: string; key: string }>("web:key", (e) => onKey(e.payload));
    // The same from Skipper's menu (Vista → Zoom with the keyboard in the page).
    const onMenu = (e: Event) => onKey((e as CustomEvent<{ id: string; key: string }>).detail);
    window.addEventListener(WEB_KEY_EVENT, onMenu);
    return () => {
      void un.then((f) => f()).catch(() => {});
      window.removeEventListener(WEB_KEY_EVENT, onMenu);
    };
  }, [page.id]);

  const act = (a: "back" | "forward" | "reload" | "home") => void webApi.action(page.id, a, { url: page.url }).catch((e) => notify(errMsg(e), "err"));
  const close = async () => {
    await webApi.close(page.id).catch(() => {});
    forgetWebPage(page.id);
    p.onClosed();
  };
  const current = here?.url || page.url;
  // 🔑: the saved logins of this site (native menu, like ⋯), then Touch ID and the page is filled.
  const keyMenu = async (e: MouseEvent) => {
    const { clientX: x, clientY: y } = e;
    const logins: Login[] = await pwApi.forPage(page.id).catch(() => fits);
    const host = (() => {
      try {
        return new URL(current).origin;
      } catch {
        return page.url;
      }
    })();
    const items: ({ label: string; hint?: string; onClick: () => void } | "sep")[] = [
      ...logins.map((l) => ({ label: `Accedi come ${l.username || "(senza utente)"}`, hint: l.name, onClick: () => void fillLogin(page.id, l) })),
      ...(logins.length ? ["sep" as const] : []),
      { label: "Nuova password per questo sito…", onClick: () => openPasswords({ create: { url: host } }) },
      { label: "Gestisci le password…", onClick: () => openPasswords({ select: logins[0]?.id }) },
    ];
    void import("@tauri-apps/api/menu")
      .then(({ Menu }) =>
        Menu.new({
          items: items.map((it) => (it === "sep" ? { item: "Separator" as const } : { text: it.hint ? `${it.label}  ·  ${it.hint}` : it.label, action: () => it.onClick() })),
        }),
      )
      .then((m) => m.popup())
      .catch(() => setMenu({ x, y, items }));
  };
  // ⋯: a native menu, drawn above the page (an HTML menu would make the page hide while open).
  const moreMenu = (e: MouseEvent) => {
    const { clientX: x, clientY: y } = e;
    const items: ({ label: string; hint?: string; onClick: () => void } | "sep")[] = [
      { label: "Copia l'indirizzo", hint: "⌘L", onClick: () => copyUrl() },
      { label: "Torna all'indirizzo salvato", onClick: () => act("home") },
      ...(Math.abs(zoom - 1) > 0.01 ? [{ label: `Zoom: ${Math.round(zoom * 100)}% → 100%`, hint: "⌘0", onClick: () => setZoom(1) }] : []),
      { label: "Modifica la pagina…", onClick: () => void editWebPage(page, p.servers) },
      "sep",
      { label: "Chiudi la pagina", hint: "libera la memoria, resti collegato", onClick: () => void close() },
      "sep",
      { label: "Elimina dall'elenco…", onClick: () => void deleteWebPage(page).then((ok) => ok && p.onClosed()) },
    ];
    void import("@tauri-apps/api/menu")
      .then(({ Menu }) =>
        Menu.new({
          items: items.map((it) => (it === "sep" ? { item: "Separator" as const } : { text: it.hint?.startsWith("⌘") ? `${it.label}  (${it.hint})` : it.label, action: () => it.onClick() })),
        }),
      )
      .then((m) => m.popup())
      // Outside Tauri (manual screenshots): the interface's own menu.
      .catch(() => setMenu({ x, y, items }));
  };

  return (
    <div className="flex h-full flex-col">
      <header className="flex items-center gap-1.5 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <h1 className="flex min-w-0 shrink-0 items-center gap-2 truncate pr-1 font-semibold" title={titles[page.id] ?? page.name}>
          <WebIcon icon={page.icon} className="size-4" /> <span className="max-w-48 truncate">{page.name}</span>
        </h1>
        <button className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Indietro (⌘[)" onClick={() => act("back")}>
          <ArrowLeft className="size-4" />
        </button>
        <button className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Avanti (⌘])" onClick={() => act("forward")}>
          <ArrowRight className="size-4" />
        </button>
        <button className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Ricarica (⌘R)" onClick={() => act("reload")}>
          {here?.loading ? <Loader2 className="size-4 animate-spin" /> : <RotateCw className="size-4" />}
        </button>
        <button className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title={`Torna a ${page.url}`} onClick={() => act("home")}>
          <Home className="size-4" />
        </button>
        <span className="min-w-0 flex-1 truncate rounded-md bg-zinc-100 px-2 py-0.5 text-xs text-zinc-500 select-text dark:bg-zinc-800/60" title={current}>
          {current.replace(/^https:\/\//, "")}
        </span>
        {download && <DownloadChip pageId={page.id} d={download} />}
        {Math.abs(zoom - 1) > 0.01 && (
          <button className="rounded-md px-1.5 py-0.5 text-xs text-zinc-500 tabular-nums hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Zoom della pagina (⌘+ ⌘− ⌘0): clic per tornare al 100%" onClick={() => setZoom(1)}>
            {Math.round(zoom * 100)}%
          </button>
        )}
        <button
          className={`rounded-md p-1.5 hover:bg-zinc-200 dark:hover:bg-zinc-800 ${fits.length ? "text-sky-600" : "text-zinc-500"}`}
          title={fits.length ? `Accedi con una password salvata (${fits.map((l) => l.username || l.name).join(", ")})` : "Password"}
          onClick={(e) => void keyMenu(e)}
        >
          <KeyRound className="size-4" />
        </button>
        <button className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Apri nel browser" onClick={() => void import("@tauri-apps/plugin-opener").then((o) => o.openUrl(current)).catch((e) => notify(errMsg(e), "err"))}>
          <ExternalLink className="size-4" />
        </button>
        <button className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Altro" onClick={moreMenu}>
          <MoreHorizontal className="size-4" />
        </button>
        <HelpButton topic="pagine-web" />
        {p.onSplit && <PinBar />}
        {p.onSplit && (
          <button className="btn" onClick={p.onSplit} title="Affianca un server, una risorsa o un'altra pagina a destra">
            <Columns2 className="size-4" /> {p.compact ? "" : "Affianca"}
          </button>
        )}
        {p.onCloseSplit && (
          <button className="rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={p.onCloseSplit} title="Chiudi la vista affiancata">
            <X className="size-4" />
          </button>
        )}
      </header>
      {captured && (
        <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 bg-sky-50 px-3 py-1.5 text-sm dark:border-zinc-800 dark:bg-sky-950/40">
          <KeyRound className="size-4 shrink-0 text-sky-600" />
          <span className="min-w-0 flex-1 truncate">
            {captured.update ? "Aggiornare la password salvata" : "Salvare la password"} per <b>{captured.site}</b>
            {captured.username ? <> ({captured.username})</> : null}?
          </span>
          <button className="btn btn-primary" onClick={() => void saveCaptured(page.id)}>
            {captured.update ? "Aggiorna" : "Salva"}
          </button>
          <button className="btn" onClick={() => void dismissCaptured(page.id, false)}>
            Non ora
          </button>
          {!captured.update && (
            <button className="btn" onClick={() => void dismissCaptured(page.id, true)}>
              Mai per questo sito
            </button>
          )}
        </div>
      )}
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
      <div ref={area} className="relative min-h-0 flex-1 bg-white dark:bg-zinc-950">
        {elsewhere ? (
          <div className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center text-sm text-zinc-500">
            <p>{page.name} è aperta in un'altra finestra di Skipper.</p>
            <button className="btn" onClick={() => claimWebPage(page.id)}>
              Mostrala qui
            </button>
          </div>
        ) : error ? (
          <div className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center text-sm text-zinc-500">
            <p>Non riesco ad aprire la pagina: {error}</p>
            <button className="btn" onClick={() => setError(null)}>
              Riprova
            </button>
          </div>
        ) : (
          (covered || status) && <div className="flex h-full items-center justify-center p-6 text-center text-sm text-zinc-400">{covered ? (byPanel ? `${page.name} è nascosta dal pannello a destra: restringilo o chiudilo.` : page.name) : status}</div>
        )}
      </div>
    </div>
  );
}

/** The page's last download, in its toolbar: the toasts of Skipper stay under the page. */
function DownloadChip({ pageId, d }: { pageId: string; d: WebDownload }) {
  // Finished: it goes away by itself after a while.
  useEffect(() => {
    if (d.state === "started") return;
    const t = window.setTimeout(() => dismissDownload(pageId, d.url), 20_000);
    return () => window.clearTimeout(t);
  }, [pageId, d.url, d.state]);
  const reveal = () => void import("@tauri-apps/plugin-opener").then((o) => o.revealItemInDir(d.path)).catch((e) => notify(errMsg(e), "err"));
  const color = d.state === "failed" ? "text-red-600 dark:text-red-400" : d.state === "done" ? "text-emerald-600 dark:text-emerald-400" : "text-zinc-500";
  return (
    <span className={`flex max-w-56 shrink-0 items-center rounded-md bg-zinc-100 text-xs dark:bg-zinc-800/60 ${color}`}>
      <button
        className="flex min-w-0 items-center gap-1 rounded-l-md py-0.5 pl-1.5 pr-1 hover:bg-zinc-200 disabled:hover:bg-transparent dark:hover:bg-zinc-700"
        disabled={d.state === "failed" || !d.path}
        title={d.state === "failed" ? `Scaricamento di ${d.name} non riuscito` : `${d.state === "started" ? "Scaricamento in" : "Scaricato in"} ${shortPath(d.path)}: clic per mostrarlo nel Finder`}
        onClick={reveal}
      >
        {d.state === "started" ? <Loader2 className="size-3.5 shrink-0 animate-spin" /> : <Download className="size-3.5 shrink-0" />}
        <span className="truncate">{d.state === "failed" ? `${d.name}: non riuscito` : d.name}</span>
      </button>
      <button className="rounded-r-md p-0.5 pr-1 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Nascondi" onClick={() => dismissDownload(pageId)}>
        <X className="size-3" />
      </button>
    </span>
  );
}
