/**
 * Tabs at the bottom of the right side of «Affianca» (like tmux windows): the pages kept open on
 * the right, the current one highlighted, + to add one. Click: switch; drag: reorder; double
 * click (or «Rinomina…» in the right-click menu): a name of your own; right click: menu.
 */
import { PanelRightClose, Plus, X } from "lucide-react";
import { useRef, useState } from "react";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";

export interface RightTab {
  key: string;
  label: string;
  /** Name given by the user (shown in place of `label`). */
  name?: string;
  /** Colour of its server. */
  dot: string | null;
  production: boolean;
  /** Notifications not read yet (web pages): a red number. */
  unread: number;
  /** Shown on the left right now (Questo Mac, a web page or a tool are one): it cannot open. */
  disabled: boolean;
}

interface Props {
  tabs: RightTab[];
  cur: number;
  onPick: (i: number) => void;
  onAdd: (e: React.MouseEvent) => void;
  onClose: (i: number) => void;
  onCloseOthers: (i: number) => void;
  onCloseAll: () => void;
  /** Puts the right side away (its tabs stay). */
  onHide: () => void;
  /** Moves the tab `from` to the place of `to` (dragging). */
  onMove: (from: number, to: number) => void;
  /** A name of your own for tab `i` (empty: back to the automatic one). */
  onRename: (i: number, name: string) => void;
}

export function RightTabs({ tabs, cur, onPick, onAdd, onClose, onCloseOthers, onCloseAll, onHide, onMove, onRename }: Props) {
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  /** The tab whose name is being typed. */
  const [editing, setEditing] = useState<string | null>(null);
  /** Esc: the input goes away without saving what was typed. */
  const cancelled = useRef(false);
  // Dragging with pointer events (HTML drag and drop is unreliable in the webview), as the tool tabs.
  const drag = useRef<{ key: string; x0: number; moved: boolean } | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const keysRef = useRef<string[]>([]);
  keysRef.current = tabs.map((t) => t.key);
  const onPointerDown = (e: React.PointerEvent, key: string) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button, input")) return;
    drag.current = { key, x0: e.clientX, moved: false };
    const move = (ev: PointerEvent) => {
      const d = drag.current;
      if (!d) return;
      if (!d.moved && Math.abs(ev.clientX - d.x0) < 5) return;
      d.moved = true;
      setDragging(d.key);
      const over = (document.elementFromPoint(ev.clientX, ev.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-right-tab]")?.dataset.rightTab;
      const keys = keysRef.current;
      const from = keys.indexOf(d.key);
      const to = over ? keys.indexOf(over) : -1;
      if (from >= 0 && to >= 0 && from !== to) onMove(from, to);
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setDragging(null);
      // The click that ends a drag does not switch tab.
      if (drag.current?.moved) setTimeout(() => (drag.current = null), 0);
      else drag.current = null;
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  return (
    <div className="flex h-6 shrink-0 items-stretch gap-px overflow-x-auto border-t border-zinc-200 bg-zinc-100 text-[11px] dark:border-zinc-800 dark:bg-zinc-900" role="tablist" aria-label="Pagine affiancate">
      {tabs.map((t, i) => {
        const active = i === cur;
        const shownName = t.name || t.label;
        return (
          <div
            key={t.key}
            role="tab"
            aria-selected={active}
            aria-disabled={t.disabled}
            data-right-tab={t.key}
            onPointerDown={(e) => onPointerDown(e, t.key)}
            title={t.disabled ? `${shownName} · è già aperto a sinistra` : `${t.unread > 0 ? `${t.unread} da leggere · ` : ""}${t.name ? `${t.name} (${t.label})` : t.label} · ${i < 8 ? `⌘${i + 1} per tornarci · ` : ""}doppio clic per rinominare · trascina per riordinare · ⌘⌥← ⌘⌥→ per scorrere`}
            onClick={() => !t.disabled && !drag.current?.moved && editing !== t.key && onPick(i)}
            onDoubleClick={(e) => !(e.target as HTMLElement).closest("button") && setEditing(t.key)}
            onMouseDown={(e) => e.button === 1 && (e.preventDefault(), onClose(i))}
            onContextMenu={(e) => {
              e.preventDefault();
              setMenu({
                x: e.clientX,
                y: e.clientY,
                items: [
                  { label: "Rinomina…", onClick: () => setEditing(t.key) },
                  ...(t.name ? [{ label: "Nome automatico", onClick: () => onRename(i, "") }] : []),
                  { label: "Chiudi", onClick: () => onClose(i) },
                  { label: "Chiudi le altre", onClick: () => onCloseOthers(i), disabled: tabs.length < 2 },
                  { label: "Chiudi tutte", onClick: onCloseAll },
                  "sep",
                  { label: "Nascondi la vista affiancata", hint: "Le linguette restano: si riapre dalla striscia a destra o con ⌘⇧\\", onClick: onHide },
                ],
              });
            }}
            className={`group relative flex max-w-56 min-w-0 shrink-0 cursor-default items-center gap-1.5 border-t-2 pr-1 pl-2 select-none ${
              active ? "border-sky-500 bg-white text-zinc-900 dark:bg-zinc-800 dark:text-zinc-100" : "border-transparent text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800/60"
            } ${t.disabled ? "opacity-50" : ""} ${dragging === t.key ? "opacity-60 ring-1 ring-sky-500 ring-inset" : ""}`}
          >
            <span className="text-zinc-400 tabular-nums">{i + 1}</span>
            {t.dot && <span className="size-2 shrink-0 rounded-full" style={{ background: t.dot }} />}
            {editing === t.key ? (
              <input
                autoFocus
                className="w-32 min-w-0 rounded-sm bg-white px-1 text-[11px] text-zinc-900 outline-1 outline-sky-500 dark:bg-zinc-950 dark:text-zinc-100"
                defaultValue={shownName}
                placeholder={t.label}
                onFocus={(e) => ((cancelled.current = false), e.currentTarget.select())}
                onBlur={(e) => {
                  if (!cancelled.current) onRename(i, e.currentTarget.value === t.label ? "" : e.currentTarget.value);
                  setEditing(null);
                }}
                onKeyDown={(e) => {
                  e.stopPropagation();
                  if (e.key === "Enter") e.currentTarget.blur();
                  if (e.key === "Escape") ((cancelled.current = true), e.currentTarget.blur());
                }}
              />
            ) : (
              <span className={`truncate ${t.production ? "text-red-600 dark:text-red-400" : ""}`}>{shownName}</span>
            )}
            {t.unread > 0 && <span className="shrink-0 rounded-full bg-red-500 px-1.5 text-[10px] font-semibold text-white tabular-nums">{t.unread}</span>}
            <button
              title="Chiudi la linguetta (le connessioni restano aperte)"
              onClick={(e) => (e.stopPropagation(), onClose(i))}
              className={`rounded-sm p-0.5 hover:bg-zinc-300 dark:hover:bg-zinc-700 ${active ? "" : "invisible group-hover:visible"}`}
            >
              <X className="size-3" />
            </button>
          </div>
        );
      })}
      <button title="Affianca un'altra pagina in una nuova linguetta" onClick={onAdd} className="flex shrink-0 items-center px-2 text-zinc-500 hover:bg-zinc-200 hover:text-zinc-900 dark:hover:bg-zinc-800 dark:hover:text-zinc-100">
        <Plus className="size-3.5" />
      </button>
      <button title="Nascondi la vista affiancata (le linguette restano) · ⌘⇧\" onClick={onHide} className="ml-auto flex shrink-0 items-center px-2 text-zinc-500 hover:bg-zinc-200 hover:text-zinc-900 dark:hover:bg-zinc-800 dark:hover:text-zinc-100">
        <PanelRightClose className="size-3.5" />
      </button>
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
    </div>
  );
}
