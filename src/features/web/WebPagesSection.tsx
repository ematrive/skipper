/** «Pagine web» in the sidebar: the saved sites, with the unread count read from their title. */
import { useState, type MouseEvent } from "react";
import { ChevronRight, Plus } from "lucide-react";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { badgeOf, listedPages, deleteWebPage, editWebPage, forgetWebPage, useWebPages, webApi, webPane, type WebPage } from "../../lib/webpages";
import { WebIcon } from "./WebIcon";

const FOLD = "connector:sidebar:web";

export function WebPagesSection(p: {
  current: string | null;
  open: string[];
  servers: { id: string; name: string }[];
  onOpen: (id: string) => void;
  onSplit?: (pane: string) => void;
  /** Narrow rail: icons only. */
  rail?: boolean;
  /** Its title as a folder of the sidebar: dragged to move it; `clicked()` false for the click ending a drag. */
  header?: { onPointerDown: (e: React.PointerEvent) => void; onContextMenu: (e: React.MouseEvent, extra?: MenuItem[]) => void; clicked: () => boolean; label?: string; icon?: React.ReactNode };
}) {
  const web = useWebPages();
  const pages = listedPages(web.pages);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [folded, setFolded] = useState(() => {
    try {
      return localStorage.getItem(FOLD) === "1";
    } catch {
      return false;
    }
  });
  const toggle = () => {
    setFolded(!folded);
    try {
      localStorage.setItem(FOLD, folded ? "0" : "1");
    } catch {
      /* not persisted */
    }
  };
  const add = () => void editWebPage(null, p.servers).then((pg) => pg && p.onOpen(pg.id));
  const pageMenu = (pg: WebPage) => (e: MouseEvent) => {
    e.preventDefault();
    const isOpen = p.open.includes(pg.id);
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { header: pg.name },
        { label: "Apri", onClick: () => p.onOpen(pg.id) },
        ...(p.onSplit && p.current !== pg.id ? [{ label: "Apri affiancata", hint: "A destra di quello corrente", onClick: () => p.onSplit!(webPane(pg.id)) }] : []),
        ...(isOpen ? [{ label: "Ricarica", onClick: () => void webApi.action(pg.id, "reload").catch(() => {}) }] : []),
        { label: "Modifica…", onClick: () => void editWebPage(pg, p.servers) },
        "sep",
        ...(isOpen
          ? [
              {
                label: "Chiudi la pagina",
                hint: "libera la memoria",
                onClick: () => {
                  void webApi.close(pg.id).catch(() => {});
                  forgetWebPage(pg.id);
                  window.dispatchEvent(new CustomEvent(WEB_CLOSED, { detail: pg.id }));
                },
              },
            ]
          : []),
        {
          label: "Elimina dall'elenco…",
          onClick: () => void deleteWebPage(pg).then((ok) => ok && window.dispatchEvent(new CustomEvent(WEB_CLOSED, { detail: pg.id }))),
        },
        "sep",
        { label: "Aggiungi pagina web…", hint: "Tasks, ntfy…", onClick: add },
      ],
    });
  };
  const menuEl = menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />;

  if (p.rail) {
    if (!pages.length) return null;
    return (
      <div className="flex flex-col items-center gap-1">
        <div className="my-0.5 w-4 border-t border-zinc-300 dark:border-zinc-700" title="Pagine web" />
        {pages.map((pg) => {
          const unread = badgeOf(web, pg.id);
          return (
            <button
              key={pg.id}
              title={`${pg.name} · ${pg.url}${unread ? ` · ${unread} da leggere` : ""}`}
              className={`relative rounded-md p-1.5 ${p.current === pg.id ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
              onClick={() => p.onOpen(pg.id)}
              onContextMenu={pageMenu(pg)}
            >
              <WebIcon icon={pg.icon} className="size-4" />
              {unread > 0 && <span className="absolute top-0.5 right-0.5 size-1.5 rounded-full bg-red-500" />}
              {!unread && p.open.includes(pg.id) && <span className="absolute top-0.5 right-0.5 size-1.5 rounded-full bg-emerald-500" />}
            </button>
          );
        })}
        {menuEl}
      </div>
    );
  }

  const shown = folded ? [] : pages;
  const unreadAll = pages.reduce((n, pg) => n + badgeOf(web, pg.id), 0);
  return (
    <div className="flex flex-col gap-0.5">
      <div className="group flex items-center">
        <button
          className="flex flex-1 items-center gap-1.5 rounded-md px-2 pt-1.5 pb-0.5 text-left text-[11px] font-semibold tracking-wide text-zinc-500 uppercase hover:text-zinc-800 dark:hover:text-zinc-200"
          title={`${folded ? "Apri la cartella" : "Chiudi la cartella"}${p.header ? " · trascina per spostarla" : ""}`}
          aria-expanded={!folded}
          onPointerDown={p.header?.onPointerDown}
          onContextMenu={(e) => (p.header ? p.header.onContextMenu(e, [{ label: "Aggiungi pagina web…", hint: "Tasks, ntfy…", onClick: add }]) : undefined)}
          onClick={() => (!p.header || p.header.clicked()) && toggle()}
        >
          <ChevronRight className={`size-3 transition-transform ${folded ? "" : "rotate-90"}`} />
          {p.header?.icon}
          <span className="flex-1 truncate">{p.header?.label ?? "Pagine web"}</span>
          {folded && unreadAll > 0 ? (
            <span className="rounded-full bg-red-500 px-1.5 text-[10px] font-semibold tracking-normal text-white tabular-nums" title={`${unreadAll} da leggere`}>
              {unreadAll}
            </span>
          ) : (
            folded && pages.length > 0 && <span className="font-normal tabular-nums opacity-70">{pages.length}</span>
          )}
        </button>
      </div>
      {shown.map((pg) => {
        const unread = badgeOf(web, pg.id);
        const isOpen = p.open.includes(pg.id);
        return (
          <button
            key={pg.id}
            className={`flex items-center gap-2 rounded-md py-1 pr-2 pl-5 text-left ${p.current === pg.id ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
            title={`${pg.url}${isOpen ? " · aperta" : ""} · tasto destro per affiancarla, modificarla o chiuderla`}
            onClick={() => p.onOpen(pg.id)}
            onContextMenu={pageMenu(pg)}
          >
            <WebIcon icon={pg.icon} />
            <span className="min-w-0 flex-1 truncate">{pg.name}</span>
            {unread > 0 ? (
              <span className="rounded-full bg-red-500 px-1.5 text-[10px] font-semibold text-white tabular-nums">{unread}</span>
            ) : (
              isOpen && <span className="size-1.5 rounded-full bg-emerald-500" title="Aperta" />
            )}
          </button>
        );
      })}
      {!folded && (
        <button className="flex items-center gap-2 rounded-md py-1 pr-2 pl-5 text-left text-xs text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={add} title="Un sito da tenere qui: Tasks, ntfy…">
          <Plus className="size-3.5" /> Aggiungi pagina web
        </button>
      )}
      {menuEl}
    </div>
  );
}

/** A page closed or deleted from the sidebar (App takes it out of the panes). */
export const WEB_CLOSED = "connector:web-closed";
