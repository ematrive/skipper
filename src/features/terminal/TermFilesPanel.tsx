/**
 * «File» panel beside the terminals: the folder of the active shell (it follows its `cd`), or
 * any folder when «Segui la shell» is off. A click opens a file in the editor below; files and
 * folders dragged onto a terminal type their path; right-click: cd, tail -f, less, download…
 */
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Eye, EyeOff, File as FileIcon, Folder, FolderUp, Link2, Link2Off, Loader2, RefreshCw, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { toAppError } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { fmtSize } from "../../lib/jobs";
import { navigate } from "../../lib/nav";
import { notifyError } from "../../lib/notify";
import { clipboardWrite } from "./TerminalPane";
import { fsApi, parentPath, type FsEntry } from "../files/fsApi";

function load(key: string, def: string): string {
  try {
    return localStorage.getItem(key) ?? def;
  } catch {
    return def;
  }
}
function store(key: string, v: string) {
  try {
    localStorage.setItem(key, v);
  } catch {
    /* not persisted */
  }
}

export const shellQuote = (s: string) => (/^[\w@%+=:,./-]+$/.test(s) ? s : `'${s.replace(/'/g, "'\\''")}'`);

export interface TermFilesPanelProps {
  connId: string;
  connName: string;
  /** Folder of the active shell (null: not known yet / no shell). */
  shellDir: string | null;
  /** Changes after Enter in the terminal: the list is read again (a file created, removed…). */
  refreshKey: number;
  onOpenFile: (path: string) => void;
  /** Types text in the active terminal; `enter`: runs it (production asks first). */
  onRun: (command: string, enter: boolean) => void;
  /** A file or folder dropped on a terminal (its id): its path is typed there. */
  onDropOnTerm: (termId: string, path: string) => void;
  onClose: () => void;
}

export function TermFilesPanel({ connId, connName, shellDir, refreshKey, onOpenFile, onRun, onDropOnTerm, onClose }: TermFilesPanelProps) {
  const { size, handle } = usePaneSize("term:files", { axis: "x", def: 300, min: 200, max: 700, edge: "start" });
  const [follow, setFollow] = useState(() => load("term:files:follow", "1") === "1");
  const [hidden, setHidden] = useState(() => load("files:hidden", "1") === "1");
  const [dir, setDir] = useState<string | null>(shellDir);
  const [entries, setEntries] = useState<FsEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [drag, setDrag] = useState<{ name: string; x: number; y: number } | null>(null);

  useEffect(() => {
    // Not following: still the shell's folder the first time it is known (not an empty panel).
    if (shellDir) setDir((d) => (follow || !d ? shellDir : d));
  }, [follow, shellDir]);

  const seq = useRef(0);
  const reload = useCallback(async () => {
    if (!dir) return;
    const n = ++seq.current;
    setLoading(true);
    try {
      const list = await fsApi.list(connId, dir);
      if (n !== seq.current) return;
      setEntries(list);
      setError(null);
    } catch (err) {
      if (n === seq.current) setError(toAppError(err).message);
    } finally {
      if (n === seq.current) setLoading(false);
    }
  }, [connId, dir]);
  useEffect(() => {
    void reload();
  }, [reload, refreshKey]);

  const shown = useMemo(
    () => entries.filter((e) => hidden || !e.name.startsWith(".")).sort((a, b) => (a.dir === b.dir ? a.name.localeCompare(b.name, "it", { numeric: true }) : a.dir ? -1 : 1)),
    [entries, hidden],
  );

  /** Browsing by hand: the panel stops following the shell. */
  const go = (d: string) => {
    if (follow) (setFollow(false), store("term:files:follow", "0"));
    setDir(d);
  };
  const toggleFollow = () => {
    const v = !follow;
    setFollow(v);
    store("term:files:follow", v ? "1" : "0");
    if (v && shellDir) setDir(shellDir);
  };

  const cd = (d: string) => onRun(`cd -- ${shellQuote(d)}`, true);
  const download = async (e: FsEntry) => {
    const to = await openDialog({ directory: true, defaultPath: load("files:downloadDir", "") || undefined, title: "Scarica in…" });
    if (!to || Array.isArray(to)) return;
    store("files:downloadDir", to);
    try {
      await fsApi.download(connId, `↓ ${e.name} da ${connName}`, [e.path], to, "rename");
    } catch (err) {
      notifyError(err);
    }
  };

  const entryMenu = (e: FsEntry, ev: React.MouseEvent) => {
    ev.preventDefault();
    ev.stopPropagation();
    const items: MenuItem[] = e.dir
      ? [
          { label: "Apri", onClick: () => go(e.path) },
          { label: "Vai qui nel terminale (cd)", hint: "⌥ clic", onClick: () => cd(e.path) },
        ]
      : [
          { label: "Apri nell'editor", onClick: () => onOpenFile(e.path) },
          { label: "Segui nel terminale (tail -f)", onClick: () => onRun(`tail -n 200 -f -- ${shellQuote(e.path)}`, true) },
          { label: "Apri con less", onClick: () => onRun(`less -- ${shellQuote(e.path)}`, true) },
          { label: "Scarica sul Mac…", onClick: () => void download(e) },
        ];
    items.push(
      "sep",
      { label: "Scrivi il percorso nel terminale", hint: "o trascinalo sul terminale", onClick: () => onRun(`${shellQuote(e.path)} `, false) },
      { label: "Copia il percorso", onClick: () => void clipboardWrite(e.path) },
      { label: "Mostra nei File", onClick: () => navigate({ type: "files", connId, path: e.dir ? e.path : parentPath(e.path) }) },
    );
    setMenu({ x: ev.clientX, y: ev.clientY, items });
  };
  const backgroundMenu = (ev: React.MouseEvent) => {
    ev.preventDefault();
    if (!dir) return;
    setMenu({
      x: ev.clientX,
      y: ev.clientY,
      items: [
        { label: "Vai qui nel terminale (cd)", onClick: () => cd(dir) },
        { label: "Aggiorna", onClick: () => void reload() },
        { label: "Mostra nei File", onClick: () => navigate({ type: "files", connId, path: dir }) },
      ],
    });
  };

  // Drag onto a terminal (pointer events: no HTML drag and drop in the webview).
  const dragRef = useRef<{ e: FsEntry; x0: number; y0: number; moved: boolean; pane: Element | null } | null>(null);
  const onRowPointerDown = (e: FsEntry, ev: React.PointerEvent) => {
    if (ev.button !== 0) return;
    dragRef.current = { e, x0: ev.clientX, y0: ev.clientY, moved: false, pane: ev.currentTarget.closest("[data-pane-box]") };
    const move = (m: PointerEvent) => {
      const d = dragRef.current;
      if (!d) return;
      if (!d.moved && Math.hypot(m.clientX - d.x0, m.clientY - d.y0) < 5) return;
      d.moved = true;
      setDrag({ name: d.e.name, x: m.clientX, y: m.clientY });
    };
    const up = (u: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      const d = dragRef.current;
      setDrag(null);
      if (!d?.moved) return void (dragRef.current = null);
      // Only a terminal of this pane (the other side of «Affianca» has terminals of its own).
      const el = (document.elementFromPoint(u.clientX, u.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-term-drop]");
      const term = el && el.closest("[data-pane-box]") === d.pane ? el.dataset.termDrop : undefined;
      if (term) onDropOnTerm(term, d.e.path);
      // The click that ends the drag does not open the entry.
      setTimeout(() => (dragRef.current = null), 0);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  const onRowClick = (e: FsEntry, ev: React.MouseEvent) => {
    if (dragRef.current?.moved) return;
    if (e.dir) return ev.altKey ? cd(e.path) : go(e.path);
    onOpenFile(e.path);
  };

  const iconBtn = "rounded p-1 text-zinc-500 hover:bg-zinc-200 hover:text-zinc-800 dark:hover:bg-zinc-800 dark:hover:text-zinc-200";
  return (
    <div className="relative flex h-full min-h-0 shrink-0 flex-col overflow-y-clip border-l border-zinc-200 bg-white text-xs dark:border-zinc-800 dark:bg-zinc-950" style={{ width: size }}>
      {handle}
      <div className="flex items-center gap-0.5 border-b border-zinc-200 px-2 py-1 dark:border-zinc-800">
        <span className="mr-1 font-semibold">File</span>
        <button className={iconBtn} disabled={!dir || dir === "/"} onClick={() => dir && go(parentPath(dir) || "/")} title="Cartella superiore">
          <FolderUp className="size-3.5" />
        </button>
        <button className={`${iconBtn} ${follow ? "text-sky-600 dark:text-sky-400" : ""}`} onClick={toggleFollow} title={follow ? "Segue la cartella della shell: clic per navigare liberamente" : "Non segue la shell: clic per tornare alla sua cartella"}>
          {follow ? <Link2 className="size-3.5" /> : <Link2Off className="size-3.5" />}
        </button>
        <button className={iconBtn} onClick={() => (setHidden(!hidden), store("files:hidden", hidden ? "0" : "1"))} title={hidden ? "Nascondi i file nascosti" : "Mostra i file nascosti"}>
          {hidden ? <Eye className="size-3.5" /> : <EyeOff className="size-3.5" />}
        </button>
        <button className={iconBtn} onClick={() => void reload()} title="Aggiorna">
          {loading ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />}
        </button>
        <span className="flex-1" />
        <button className={iconBtn} onClick={onClose} title="Chiudi il pannello">
          <X className="size-3.5" />
        </button>
      </div>
      {/* Long paths keep their end in sight (direction rtl + an LTR mark). */}
      <div className="truncate border-b border-zinc-200 px-2 py-0.5 font-mono text-[11px] text-zinc-500 dark:border-zinc-800" style={{ direction: "rtl", textAlign: "left" }} title={dir ?? ""}>
        {dir ? `‎${dir}` : "cartella della shell non ancora nota"}
      </div>
      {error && <p className="bg-red-50 px-2 py-1 whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      <div className="min-h-0 flex-1 overflow-auto py-0.5" onContextMenu={backgroundMenu}>
        {shown.map((e) => (
          <div
            key={e.path}
            className="flex cursor-default items-center gap-1.5 px-2 py-0.5 select-none hover:bg-zinc-100 dark:hover:bg-zinc-800/60"
            onPointerDown={(ev) => onRowPointerDown(e, ev)}
            onClick={(ev) => onRowClick(e, ev)}
            onContextMenu={(ev) => entryMenu(e, ev)}
            title={e.dir ? `${e.path}\nClic: apri · ⌥ clic: cd nel terminale · trascina sul terminale per scriverne il percorso` : `${e.path}\nClic: apri nell'editor · trascina sul terminale per scriverne il percorso`}
          >
            {e.dir ? <Folder className="size-3.5 shrink-0 text-sky-600" /> : <FileIcon className="size-3.5 shrink-0 text-zinc-400" />}
            <span className={`min-w-0 flex-1 truncate ${e.name.startsWith(".") ? "text-zinc-500" : ""} ${e.link ? "italic" : ""}`}>{e.name}</span>
            {!e.dir && <span className="shrink-0 text-[10px] text-zinc-400 tabular-nums">{fmtSize(e.size)}</span>}
          </div>
        ))}
        {!shown.length && !loading && !error && dir && <p className="px-2 py-1 text-zinc-500">Cartella vuota</p>}
      </div>
      {drag && (
        <div className="pointer-events-none fixed z-50 rounded bg-sky-600 px-1.5 py-0.5 font-mono text-[11px] text-white shadow" style={{ left: drag.x + 12, top: drag.y + 8 }}>
          {drag.name}
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  );
}
