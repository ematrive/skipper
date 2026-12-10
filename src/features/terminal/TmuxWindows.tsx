/**
 * Windows of the active tab's tmux session, as a thin strip under the tabs: click to switch,
 * + for a new one (in the active pane's folder), right-click to rename or close.
 */
import { Plus } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { prodNote } from "../../lib/prodConfirm";
import { termApi, type TmuxAction, type TmuxWindow } from "./termApi";

export function TmuxWindows({ connId, session, production, connName, tick, onAction }: { connId: string; session: string; production?: boolean; connName?: string; /** Grows after an action or Enter: read again. */ tick: number; onAction: (a: TmuxAction) => Promise<void> }) {
  const [windows, setWindows] = useState<TmuxWindow[]>([]);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const seq = useRef(0);

  const load = useCallback(() => {
    const n = ++seq.current;
    termApi.tmuxWindows(connId, session).then(
      (w) => n === seq.current && setWindows(w),
      // Session not there (yet, or closed): no strip.
      () => n === seq.current && setWindows([]),
    );
  }, [connId, session]);
  useEffect(() => {
    setWindows([]);
  }, [session]);
  useEffect(() => {
    // Right away, and again shortly after: a new session takes a moment to exist.
    load();
    const again = setTimeout(load, 1500);
    return () => clearTimeout(again);
  }, [load, tick]);
  useEffect(() => {
    const iv = setInterval(() => {
      if (document.visibilityState === "visible" && ref.current?.offsetParent) load();
    }, 5000);
    return () => clearInterval(iv);
  }, [load]);

  const act = async (a: TmuxAction) => {
    await onAction(a);
    load();
  };
  const rename = async (w: TmuxWindow) => {
    const v = await formDialog({ title: "Nome della finestra tmux", fields: [{ name: "n", label: "Nome", value: w.name }], confirmLabel: "Rinomina" });
    const name = v?.n.trim();
    if (name && name !== w.name) await act({ kind: "renameWindow", index: w.index, name });
  };
  const kill = async (w: TmuxWindow) => {
    const ok = await confirmDialog({
      title: `${production ? "PRODUZIONE — " : ""}Chiudere la finestra «${w.name}»?`,
      body: `I programmi in esecuzione nella finestra ${w.index} della sessione ${session} vengono chiusi.${windows.length === 1 ? " È l'ultima finestra: si chiude anche la sessione." : ""}${production ? `\n\n${prodNote(connName ?? "questo server")}` : ""}`,
      confirmLabel: "Chiudi la finestra",
      danger: true,
    });
    if (ok) await act({ kind: "killWindow", index: w.index });
  };

  if (!windows.length) return <div ref={ref} />;
  return (
    <div ref={ref} className="flex items-center gap-0.5 overflow-x-auto border-b border-zinc-200 bg-zinc-50 px-2 py-0.5 text-[11px] dark:border-zinc-800 dark:bg-zinc-900/60">
      <span className="mr-1 shrink-0 text-[10px] font-semibold text-emerald-700 dark:text-emerald-400" title={`Finestre della sessione tmux ${session}`}>
        tmux
      </span>
      {windows.map((w) => (
        <button
          key={w.index}
          className={`flex shrink-0 items-center gap-1 rounded px-1.5 py-px ${w.active ? "bg-zinc-200 font-medium dark:bg-zinc-800" : "text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800/60"}`}
          onClick={() => !w.active && void act({ kind: "selectWindow", index: w.index })}
          onDoubleClick={() => void rename(w)}
          onContextMenu={(e) => {
            e.preventDefault();
            setMenu({
              x: e.clientX,
              y: e.clientY,
              items: [
                { label: "Rinomina…", onClick: () => void rename(w) },
                { label: "Chiudi la finestra…", onClick: () => void kill(w) },
              ],
            });
          }}
          title={`Finestra ${w.index}${w.panes > 1 ? ` · ${w.panes} pannelli` : ""}\nClic: mostra · doppio clic: rinomina · tasto destro: rinomina o chiudi`}
        >
          <span className="text-zinc-400 tabular-nums">{w.index}</span>
          <span className="max-w-40 truncate">{w.name}</span>
          {w.panes > 1 && <span className="text-[9px] text-zinc-400">▦{w.panes}</span>}
        </button>
      ))}
      <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => void act({ kind: "newWindow" })} title="Nuova finestra tmux (nella cartella del pannello attivo)">
        <Plus className="size-3" />
      </button>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  );
}
