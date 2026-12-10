/**
 * The shared procedures as a tree of folders (the folders of the repository). A procedure is
 * dragged onto a folder (or onto «Condivise» for the top) to move it; right click → «Sposta in…».
 * Pointer events, not HTML5 drag & drop (Tauri's window drop handling intercepts native drags).
 */
import { ChevronDown, ChevronRight, FileWarning, Folder, FolderOpen, Plus } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import type { ProcedureInfo } from "./procApi";

const COLLAPSED_KEY = "procedures:collapsed";
/** Hovering a closed folder this long while dragging opens it. */
const SPRING_MS = 700;

interface Node {
  name: string;
  path: string;
  folders: Node[];
  items: ProcedureInfo[];
}

function build(items: ProcedureInfo[]): Node {
  const root: Node = { name: "", path: "", folders: [], items: [] };
  for (const p of items) {
    let n = root;
    if (p.folder) {
      for (const seg of p.folder.split("/")) {
        const path = n.path ? `${n.path}/${seg}` : seg;
        let c = n.folders.find((f) => f.name === seg);
        if (!c) {
          c = { name: seg, path, folders: [], items: [] };
          n.folders.push(c);
        }
        n = c;
      }
    }
    n.items.push(p);
  }
  const sort = (n: Node) => {
    n.folders.sort((a, b) => a.name.localeCompare(b.name));
    n.items.sort((a, b) => a.title.localeCompare(b.title));
    n.folders.forEach(sort);
  };
  sort(root);
  return root;
}

/** Every folder of the tree (for «Sposta in…»). */
export function allFolders(items: ProcedureInfo[]): string[] {
  const out = new Set<string>();
  for (const p of items) {
    const segs = p.folder ? p.folder.split("/") : [];
    for (let i = 1; i <= segs.length; i++) out.add(segs.slice(0, i).join("/"));
  }
  return [...out].sort();
}

function loadCollapsed(): Set<string> {
  try {
    return new Set(JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]") as string[]);
  } catch {
    return new Set();
  }
}

interface Drag {
  id: string;
  title: string;
  from: string;
  x: number;
  y: number;
  /** Past the threshold: a real drag (not a click). */
  moving: boolean;
  over: string | null;
}

export function ProcedureTree({
  title,
  items,
  selected,
  disabled,
  empty,
  onChoose,
  onMove,
  onNewIn,
  onMoveToNew,
}: {
  title: ReactNode;
  items: ProcedureInfo[];
  selected: string | null;
  disabled: boolean;
  empty: string;
  onChoose: (p: ProcedureInfo) => void;
  onMove: (id: string, folder: string) => void;
  onNewIn: (folder: string) => void;
  onMoveToNew: (p: ProcedureInfo) => void;
}) {
  const tree = useMemo(() => build(items), [items]);
  const folders = useMemo(() => allFolders(items), [items]);
  const [collapsed, setCollapsed] = useState<Set<string>>(loadCollapsed);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; p: ProcedureInfo } | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const justDragged = useRef(false);
  const spring = useRef<{ folder: string; timer: number } | null>(null);
  const onMoveRef = useRef(onMove);
  onMoveRef.current = onMove;
  const dragging = drag !== null;

  const toggle = (path: string, open?: boolean) =>
    setCollapsed((c) => {
      const n = new Set(c);
      const isOpen = !n.has(path);
      if (open ?? !isOpen) n.delete(path);
      else n.add(path);
      try {
        localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...n]));
      } catch {
        /* storage unavailable */
      }
      return n;
    });

  // The drag follows the pointer on the whole window.
  useEffect(() => {
    if (!dragging) return;
    const target = (x: number, y: number) => {
      const el = document.elementFromPoint(x, y)?.closest("[data-proc-folder]");
      return el ? (el.getAttribute("data-proc-folder") ?? "") : null;
    };
    const move = (e: PointerEvent) => {
      const d = dragRef.current;
      if (!d) return;
      const moving = d.moving || Math.hypot(e.clientX - d.x, e.clientY - d.y) > 4;
      const over = moving ? target(e.clientX, e.clientY) : null;
      if (over !== spring.current?.folder) {
        if (spring.current) window.clearTimeout(spring.current.timer);
        spring.current = over !== null && over !== "" ? { folder: over, timer: window.setTimeout(() => toggle(over, true), SPRING_MS) } : null;
      }
      const next = { ...d, moving, over, x: moving ? e.clientX : d.x, y: moving ? e.clientY : d.y };
      dragRef.current = next;
      setDrag(next);
    };
    const up = () => {
      const d = dragRef.current;
      if (spring.current) window.clearTimeout(spring.current.timer);
      spring.current = null;
      dragRef.current = null;
      setDrag(null);
      if (d?.moving) {
        justDragged.current = true;
        setTimeout(() => (justDragged.current = false), 0);
        if (d.over !== null && d.over !== d.from) onMoveRef.current(d.id, d.over);
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
    };
  }, [dragging]);

  const dropClass = (folder: string) => (drag?.moving && drag.over === folder ? (folder === drag.from ? "bg-zinc-100 dark:bg-zinc-800" : "bg-sky-100 ring-1 ring-sky-500 dark:bg-sky-950") : "");

  const item = (p: ProcedureInfo, depth: number) => {
    const active = selected === p.id;
    const ghost = drag?.moving && drag.id === p.id;
    return (
      <button
        key={p.id}
        data-proc-item={p.id}
        className={`flex w-full items-center gap-1 rounded py-1.5 pr-2 text-left text-sm select-none ${active ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"} ${ghost ? "opacity-40" : ""}`}
        style={{ paddingLeft: 8 + depth * 14 }}
        onPointerDown={(e) => {
          if (e.button !== 0 || disabled) return;
          const d = { id: p.id, title: p.title, from: p.folder, x: e.clientX, y: e.clientY, moving: false, over: null };
          dragRef.current = d;
          setDrag(d);
        }}
        onClick={() => !justDragged.current && onChoose(p)}
        onContextMenu={(e) => {
          e.preventDefault();
          setMenu({ x: e.clientX, y: e.clientY, p });
        }}
        title={p.error ?? p.description}
      >
        {p.error && <FileWarning className={`size-3.5 shrink-0 ${active ? "" : "text-red-600"}`} />}
        <span className="flex-1 truncate">{p.title}</span>
        {p.changed && <span className={`text-[10px] ${active ? "" : "text-amber-600"}`}>modificata</span>}
      </button>
    );
  };

  const folder = (n: Node, depth: number): ReactNode => {
    const open = !collapsed.has(n.path);
    return (
      <div key={n.path} data-proc-folder={n.path} className={`rounded ${dropClass(n.path)}`}>
        <div className="group flex items-center gap-1 rounded py-1 pr-1 text-sm text-zinc-600 hover:bg-zinc-100 dark:text-zinc-300 dark:hover:bg-zinc-800" style={{ paddingLeft: 4 + depth * 14 }}>
          <button className="flex min-w-0 flex-1 items-center gap-1 text-left" onClick={() => toggle(n.path)} title={n.path}>
            {open ? <ChevronDown className="size-3.5 shrink-0 text-zinc-400" /> : <ChevronRight className="size-3.5 shrink-0 text-zinc-400" />}
            {open ? <FolderOpen className="size-3.5 shrink-0 text-amber-500" /> : <Folder className="size-3.5 shrink-0 text-amber-500" />}
            <span className="truncate">{n.name}</span>
          </button>
          {!disabled && (
            <button className="invisible rounded p-0.5 group-hover:visible hover:bg-zinc-200 dark:hover:bg-zinc-700" onClick={() => onNewIn(n.path)} title={`Nuova procedura in ${n.path}`}>
              <Plus className="size-3" />
            </button>
          )}
        </div>
        {open && (
          <>
            {n.folders.map((f) => folder(f, depth + 1))}
            {n.items.map((p) => item(p, depth + 1))}
          </>
        )}
      </div>
    );
  };

  const menuItems = (p: ProcedureInfo): MenuItem[] => [
    {
      label: "Sposta in…",
      children: [
        { label: "Condivise (in cima)", disabled: p.folder === "", onClick: () => onMove(p.id, "") },
        ...folders.map((f): MenuItem => ({ label: f, disabled: f === p.folder, onClick: () => onMove(p.id, f) })),
        "sep",
        { label: "Nuova cartella…", onClick: () => onMoveToNew(p) },
      ],
    },
    { label: "Nuova procedura qui…", onClick: () => onNewIn(p.folder) },
  ];

  return (
    <div data-proc-folder="" className={`mb-2 rounded ${dropClass("")}`}>
      <div className="flex items-center px-2 pt-1 text-[11px] font-semibold text-zinc-500 uppercase">
        <span className="flex-1">{title}</span>
        <button className="rounded p-0.5 hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={() => onNewIn("")} title="Nuova" disabled={disabled}>
          <Plus className="size-3.5" />
        </button>
      </div>
      {tree.folders.map((f) => folder(f, 0))}
      {tree.items.map((p) => item(p, 0))}
      {!items.length && <p className="px-2 py-1 text-xs text-zinc-400">{empty}</p>}
      {drag?.moving && (
        <div className="pointer-events-none fixed z-50 rounded bg-sky-600 px-2 py-1 text-xs text-white shadow-lg" style={{ left: drag.x + 12, top: drag.y + 8 }}>
          {drag.title}
          {drag.over !== null && drag.over !== drag.from && <span className="opacity-80"> → {drag.over || "Condivise"}</span>}
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menuItems(menu.p)} onClose={() => setMenu(null)} />}
    </div>
  );
}
