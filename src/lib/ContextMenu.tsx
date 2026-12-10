import { ChevronRight } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";

export type MenuItem =
  | { label: ReactNode; onClick?: () => void; disabled?: boolean; hint?: string; children?: MenuItem[]; key?: string }
  | { header: string }
  | "sep";

/** Right-click menu at (x, y), with one level of submenus. Closes on outside click / Esc. */
export function ContextMenu({ x, y, items, onClose }: { x: number; y: number; items: MenuItem[]; onClose: () => void }) {
  return (
    <>
      <MenuBackdrop onClose={onClose} />
      <MenuList x={x} y={y} items={items} onClose={onClose} />
    </>
  );
}

/**
 * Catches the click outside a menu or a popover. It does not hide a web page under it
 * (data-overlay-ignore: only the menu itself does, where it covers the page); a click in the page
 * goes to the page's own view, so the menu also closes when the window loses the focus.
 */
export function MenuBackdrop({ onClose }: { onClose: () => void }) {
  useEffect(() => {
    window.addEventListener("blur", onClose);
    return () => window.removeEventListener("blur", onClose);
  }, [onClose]);
  return <div data-overlay-ignore className="fixed inset-0 z-40" onClick={onClose} onContextMenu={(e) => (e.preventDefault(), onClose())} />;
}

function MenuList({ x, y, items, onClose }: { x: number; y: number; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: x, top: y });
  const [sub, setSub] = useState<{ i: number; x: number; y: number } | null>(null);
  // Keep the menu inside the window (again when its items change, e.g. a submenu filled late).
  useLayoutEffect(() => {
    const r = ref.current?.getBoundingClientRect();
    if (!r) return;
    setPos({ left: Math.max(4, Math.min(x, window.innerWidth - r.width - 4)), top: Math.max(4, Math.min(y, window.innerHeight - r.height - 4)) });
  }, [x, y, items.length]);
  useLayoutEffect(() => {
    // Capture phase: Esc closes the menu even when the focus is in a terminal or an editor
    // (which would otherwise swallow it, or send it to the remote shell).
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      onClose();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [onClose]);
  const open = sub !== null ? items[sub.i] : null;
  return (
    <>
      <div
        ref={ref}
        role="menu"
        className="anim-pop fixed z-50 max-h-[80vh] min-w-52 overflow-y-auto rounded-md border border-zinc-200 bg-white py-1 font-sans text-xs shadow-lg dark:border-zinc-700 dark:bg-zinc-900"
        style={pos}
      >
        {items.map((it, i) => {
          if (it === "sep") return <div key={`i${i}`} className="my-1 border-t border-zinc-200 dark:border-zinc-800" />;
          if ("header" in it)
            return (
              <div key={`i${i}`} className="px-3 pt-1 pb-0.5 text-[10px] tracking-wide text-zinc-400 uppercase">
                {it.header}
              </div>
            );
          return (
            <button
              // Own keys (a version id) and positions apart: «2» and the 3rd separator must not clash.
              key={it.key != null ? `k${it.key}` : `i${i}`}
              role="menuitem"
              disabled={it.disabled}
              title={it.hint}
              className={`flex w-full items-center gap-2 px-3 py-1 text-left hover:bg-zinc-100 disabled:opacity-40 disabled:hover:bg-transparent dark:hover:bg-zinc-800 ${sub?.i === i ? "bg-zinc-100 dark:bg-zinc-800" : ""}`}
              onMouseEnter={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                setSub(it.children ? { i, x: r.right - 2, y: r.top - 4 } : null);
              }}
              onClick={() => {
                if (it.children) return;
                it.onClick?.();
                onClose();
              }}
            >
              <span className="min-w-0 flex-1 truncate">{it.label}</span>
              {it.children && <ChevronRight className="size-3 opacity-60" />}
            </button>
          );
        })}
      </div>
      {open && open !== "sep" && "children" in open && open.children && (
        <MenuList key={sub!.i} x={sub!.x} y={sub!.y} items={open.children.length ? open.children : [{ label: "(nessuna)", disabled: true }]} onClose={onClose} />
      )}
    </>
  );
}
