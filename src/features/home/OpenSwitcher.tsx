/**
 * ⌃Tab: switches between the open things like ⌘Tab between apps. Holding ⌃, every Tab moves to the
 * next (⇧Tab to the previous); releasing ⌃ jumps there. A quick ⌃Tab goes back to the previous one.
 * Capture phase, before terminals and editors (which would type a tab).
 */
import { useEffect, useReducer, useRef, useState } from "react";
import { openSnapshot, recentOpen, useOpenItems, type OpenItem } from "../../lib/openitems";
import { OpenIcon, OpenStatusDot } from "./OpenNow";

/** Before showing the list: a quick ⌃Tab jumps without the list flashing (and the web page hiding). */
const SHOW_AFTER_MS = 150;

export function OpenSwitcher({ onGo, fromItem }: { onGo: (it: OpenItem) => void; fromItem: boolean }) {
  // Keys in the order of the moment ⌃Tab was pressed: the list does not move while choosing.
  // Kept in a ref, not in state: a quick ⌃Tab releases ⌃ before React has drawn again.
  const st = useRef<{ keys: string[] | null; index: number }>({ keys: null, index: 0 });
  const props = useRef({ fromItem, onGo });
  props.current = { fromItem, onGo };
  const [visible, setVisible] = useState(false);
  const [, redraw] = useReducer((x: number) => x + 1, 0);
  const setIndex = (i: number) => {
    st.current.index = i;
    redraw();
  };

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const close = () => {
      clearTimeout(timer);
      st.current.keys = null;
      setVisible(false);
      redraw();
    };
    const go = (key: string | undefined) => {
      const it = key ? openSnapshot().items.find((x) => x.key === key) : undefined;
      close();
      if (it) props.current.onGo(it);
    };
    const onDown = (e: KeyboardEvent) => {
      const { keys: k, index: i } = st.current;
      if (e.key === "Tab" && e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        e.stopPropagation();
        if (k) {
          setIndex((i + (e.shiftKey ? -1 : 1) + k.length) % k.length);
          return;
        }
        const list = recentOpen(openSnapshot().items, openSnapshot().panes).map((x) => x.it.key);
        if (!list.length) return;
        // The first is the one in front (when something open is): start from the one before.
        const start = props.current.fromItem ? 1 : 0;
        st.current.keys = list;
        setIndex(e.shiftKey ? list.length - 1 : start % list.length);
        timer = setTimeout(() => setVisible(true), SHOW_AFTER_MS);
        return;
      }
      if (!k) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        close();
      } else if (e.key === "Enter") {
        e.preventDefault();
        e.stopPropagation();
        go(k[i]);
      } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        e.stopPropagation();
        setIndex((i + (e.key === "ArrowUp" ? -1 : 1) + k.length) % k.length);
      }
    };
    const onUp = (e: KeyboardEvent) => {
      const { keys: k, index: i } = st.current;
      if (k && e.key === "Control") go(k[i]);
    };
    // Another app in front: nothing to jump to.
    const onBlur = () => st.current.keys && close();
    window.addEventListener("keydown", onDown, true);
    window.addEventListener("keyup", onUp, true);
    window.addEventListener("blur", onBlur);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("keydown", onDown, true);
      window.removeEventListener("keyup", onUp, true);
      window.removeEventListener("blur", onBlur);
    };
  }, []);

  const { items, panes } = useOpenItems();
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  });
  const { keys, index } = st.current;
  if (!keys || !visible) return null;
  const where = new Map(recentOpen(items, panes).map((x) => [x.it.key, x.where]));
  const rows = keys.map((k) => items.find((x) => x.key === k));

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/20 pt-[14vh]" onMouseDown={(e) => e.preventDefault()}>
      <div className="flex max-h-[66vh] w-[520px] max-w-[calc(100vw-32px)] flex-col overflow-hidden rounded-lg border border-zinc-200 bg-white shadow-2xl dark:border-zinc-700 dark:bg-zinc-900">
        <div className="border-b border-zinc-200 px-3 py-1.5 text-xs text-zinc-500 dark:border-zinc-800">Aperte · tieni premuto ⌃ e premi Tab per scorrere, rilascia per andarci</div>
        <div ref={list} className="overflow-y-auto p-1" role="listbox">
          {rows.map((it, n) =>
            it ? (
              <button
                key={it.key}
                role="option"
                aria-selected={n === index}
                className={`flex w-full items-center gap-2 rounded px-2 py-1.5 text-left ${n === index ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`}
                onMouseEnter={() => setIndex(n)}
                onClick={() => {
                  st.current.keys = null;
                  setVisible(false);
                  onGo(it);
                }}
              >
                <OpenIcon icon={it.icon} className="size-4 shrink-0 opacity-70" />
                <span className="min-w-0 truncate">{it.title}</span>
                <span className={`min-w-0 flex-1 truncate text-xs ${n === index ? "text-sky-100" : "text-zinc-500"}`}>{[where.get(it.key), it.detail].filter(Boolean).join(" · ")}</span>
                {panes[it.pane]?.production && <span className="rounded bg-red-600 px-1 text-[9px] font-bold text-white">PROD</span>}
                <OpenStatusDot it={it} />
              </button>
            ) : null,
          )}
        </div>
      </div>
    </div>
  );
}
