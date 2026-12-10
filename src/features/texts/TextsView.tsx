/**
 * «Testi» (Questo Mac): a tabbed text editor in the style of Sublime Text, for the files of the
 * Mac and for untitled texts. Open tabs, unsaved text included, come back after a restart.
 */
import { setTextsFlusher } from "../../lib/textsOwner";
import { invoke } from "@tauri-apps/api/core";
import { elementAtDrop } from "../../lib/nativeDrop";
import { ownsKeys, useActiveSide } from "../../lib/active";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { linter, lintGutter, type Diagnostic } from "@codemirror/lint";
import { indentSelection } from "@codemirror/commands";
import { Annotation, Transaction, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import CodeMirror, { type ReactCodeMirrorRef } from "@uiw/react-codemirror";
import { AlignLeft, FileText, FolderOpen, MoreHorizontal, Plus, Save, Search, SquareTerminal, Wand2, WrapText, X } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { toAppError } from "../../lib/api";
import { notify } from "../../lib/notify";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog } from "../../lib/dialog";
import { navigate } from "../../lib/nav";
import { notesApi, openNotes, putNote } from "../../lib/notes";
import { emptyNote } from "../../lib/noteText";
import { useTheme } from "../../lib/theme";
import { checkText } from "../files/checks";
import { FILE_TYPES, fileType, preferredType, rememberType } from "../files/fileTypes";
import { CsvTable } from "../files/CsvTable";
import { csvFieldAt, detectSeparator, sepName } from "../files/csv";
import { usePaneSize } from "../../lib/colwidths";
import { fsApi } from "../files/fsApi";
import { setShownTexts, tabName } from "./textsShown";
import { detectIndent, formatText, type FormatError } from "../files/format";
import { applyTool, selectionInfo, sublimeKeymap, TOOL_MENU, TOOLS } from "../files/textTools";
import { HelpButton } from "../help/HelpButton";
import { EditorShortcuts } from "../files/EditorShortcuts";
import { fileIndent, pasteIndent } from "../../lib/pasteIndent";
import { usePublishOpen } from "../../lib/openitems";
import { useWidth } from "../../lib/useWidth";
import { versionsApi } from "../../lib/versions";
import { whenLabel } from "../../lib/noteText";
import { VersionsPanel, type VersionEntry } from "../versions/VersionsPanel";
import { cellCount, cellStyle, gridStyle, grow, GridLines, paneMenuItems, remapIndex, remapPanes, SplitButton, useSplitGrid, type GridShape, type PaneTarget } from "../../lib/splitGrid";

const FS = "local";

export interface Buffer {
  id: string;
  /** null = untitled. */
  path: string | null;
  name: string;
  text: string;
  /** Text as last read or saved ("" for an untitled one). */
  saved: string;
  /** File type id (fileTypes.ts). */
  lang: string;
  /** Modification time on disk when read / saved (unix seconds). */
  modified: number | null;
  /** The file uses CRLF line endings: kept when saving (the editor works with LF). */
  crlf?: boolean;
  /** CSV: the table next to the text, or instead of it. */
  view?: "split" | "table";
}

/** A request from outside (cedit/palette/«Apri con»): open these files, or a new text. */
export interface TextsRequest {
  n: number;
  paths?: string[];
  create?: boolean;
  /** A new text holding this (from Claude Code), not saved; `name` gives the highlighting. */
  content?: string;
  name?: string;
}

const RECENT = "connector:texts:recent";
const ACTIVE = "connector:texts:active";
const baseName = (p: string) => p.replace(/\/+$/, "").split("/").pop() ?? p;
const dirName = (p: string) => p.replace(/\/[^/]*$/, "") || "/";
/** Name on the tab: a file by its name; an untitled text by its first line, like Sublime («Senza titolo N» while it's empty). */
const isDirty = (b: Buffer) => b.text !== b.saved || (!b.path && b.text !== "");

function readRecent(): string[] {
  try {
    return JSON.parse(localStorage.getItem(RECENT) ?? "[]") as string[];
  } catch {
    return [];
  }
}
function pushRecent(path: string) {
  try {
    localStorage.setItem(RECENT, JSON.stringify([path, ...readRecent().filter((p) => p !== path)].slice(0, 50)));
  } catch {
    /* not persisted */
  }
}
/** Subsequence match («cfgapp» → «config/app.php»), lower score = better. */
function fuzzy(q: string, s: string): number | null {
  const a = q.toLowerCase();
  const b = s.toLowerCase();
  if (!a) return 0;
  const sub = b.indexOf(a);
  if (sub >= 0) return sub;
  let i = 0;
  let gaps = 0;
  for (let j = 0; j < b.length && i < a.length; j++) {
    if (b[j] === a[i]) i++;
    else if (i > 0) gaps++;
  }
  return i === a.length ? 100 + gaps : null;
}
const toDiag = (p: { from: number; to: number; severity: "error" | "warning"; message: string }, len: number): Diagnostic => ({
  from: Math.min(p.from, len),
  to: Math.min(Math.max(p.to, p.from), len),
  severity: p.severity,
  message: p.message,
  source: "Skipper",
});

/**
 * The same text in both panes: two editors kept in step change by change (not by replacing
 * the whole text), so each keeps its own cursor and scroll position.
 */
const Synced = Annotation.define<boolean>();
const twins = new Map<string, Set<EditorView>>();
function twinSync(bufId: string): Extension {
  return EditorView.updateListener.of((u) => {
    for (const tr of u.transactions) {
      if (!tr.docChanged || tr.annotation(Synced)) continue;
      for (const other of twins.get(bufId) ?? []) {
        if (other === u.view || other.state.doc.length !== tr.startState.doc.length) continue;
        other.dispatch({ changes: tr.changes, annotations: [Synced.of(true), Transaction.addToHistory.of(false)] });
      }
    }
  });
}

interface Cursor {
  line: number;
  col: number;
  sel: string | null;
  pos: number;
}

/** One editor per tab (kept mounted: each tab keeps its undo history and cursor). */
const TabEditor = memo(function TabEditor({
  buf,
  slot,
  cell,
  focused,
  ring,
  wrap,
  onChange,
  onView,
  onCursor,
  onFocusPane,
}: {
  buf: Buffer;
  /** Pane showing this tab (null = hidden, but kept mounted for its undo history). */
  slot: number | null;
  /** The pane the toolbar and the shortcuts act on. */
  focused: boolean;
  /** Its place in the panes grid. */
  cell?: CSSProperties;
  /** Highlight the focused pane (only with more panes). */
  ring: boolean;
  wrap: boolean;
  onChange: (id: string, text: string) => void;
  onView: (v: EditorView | null) => void;
  onCursor: (c: Cursor) => void;
  onFocusPane: (slot: number) => void;
}) {
  const active = focused;
  const { resolved } = useTheme();
  const ref = useRef<ReactCodeMirrorRef>(null);
  const type = fileType(buf.lang);
  const [lang, setLang] = useState<Extension>([]);
  useEffect(() => {
    let alive = true;
    type.load().then(
      (ext) => alive && setLang(ext),
      () => alive && setLang([]),
    );
    return () => {
      alive = false;
    };
  }, [type]);
  useEffect(() => {
    if (active) onView(ref.current?.view ?? null);
  });
  // Registered as a twin of the other editor of the same text (second pane).
  useEffect(() => {
    const v = ref.current?.view;
    if (!v) return;
    const set = twins.get(buf.id) ?? new Set<EditorView>();
    set.add(v);
    twins.set(buf.id, set);
    return () => {
      set.delete(v);
      if (!set.size) twins.delete(buf.id);
    };
  });
  // Indentation guessed once per tab (not at every keystroke).
  const [indent, setIndent] = useState(() => detectIndent(buf.saved || buf.text));
  // A new text starts empty, with nothing to guess from: guessed again once it has a few lines.
  const guessed = useRef(!!(buf.saved || buf.text).trim());
  const [setup] = useState(() => ({ autocompletion: false, crosshairCursor: true, tabSize: indent.width }));
  // Diff and log: leading spaces are content, a paste stays as it is.
  const langRef = useRef(buf.lang);
  langRef.current = buf.lang;
  const change = useCallback((t: string) => onChange(buf.id, t), [buf.id, onChange]);
  const extensions = useMemo(() => {
    const out: Extension[] = [
      lang,
      sublimeKeymap,
      fileIndent(indent),
      pasteIndent(() => langRef.current === "diff" || langRef.current === "log"),
      lintGutter(),
      twinSync(buf.id),
      EditorView.updateListener.of((u) => {
        if (!guessed.current && u.docChanged && u.state.doc.lines >= 3) {
          guessed.current = true;
          const d = detectIndent(u.state.doc.toString());
          if (d.tabs !== indent.tabs || d.width !== indent.width) setIndent(d);
        }
        if (u.selectionSet || u.docChanged) {
          const head = u.state.selection.main.head;
          const l = u.state.doc.lineAt(head);
          onCursor({ line: l.number, col: head - l.from + 1, sel: selectionInfo(u.state), pos: head });
        }
      }),
    ];
    if (wrap) out.push(EditorView.lineWrapping);
    const kind = type.lint;
    if (kind && kind !== "php") out.push(linter(async (v) => (await checkText(kind, v.state.doc.toString())).map((p) => toDiag(p, v.state.doc.length)), { delay: 400 }));
    return out;
  }, [lang, wrap, type, buf.id, indent]); // eslint-disable-line react-hooks/exhaustive-deps
  const view = type.table ? buf.view : undefined;
  const { size: tableW, handle: tableHandle } = usePaneSize("texts:csvTable", { axis: "x", edge: "start", def: 480, min: 200, max: 1600 });
  const pick = (pos: number) => {
    const v = ref.current?.view;
    if (!v) return;
    v.dispatch({ selection: { anchor: pos }, scrollIntoView: true });
    v.focus();
  };
  return (
    <div
      className={slot !== null ? `flex min-h-0 min-w-0 overflow-hidden ${ring ? "ring-1 ring-sky-500/60 ring-inset" : ""}` : "hidden"}
      style={slot !== null ? cell : undefined}
      onMouseDownCapture={() => slot !== null && onFocusPane(slot)}
      onFocusCapture={() => slot !== null && onFocusPane(slot)}
    >
      <CodeMirror ref={ref} value={buf.text} height="100%" className={`h-full min-w-0 flex-1 text-[13px] ${view === "table" ? "hidden" : ""}`} theme={resolved} extensions={extensions} onChange={change} basicSetup={setup} autoFocus={active} />
      {view && slot !== null && (
        <div className={`relative flex min-w-0 ${view === "split" ? "shrink-0 border-l border-zinc-200 dark:border-zinc-800" : "flex-1"}`} style={view === "split" ? { width: tableW } : undefined}>
          {view === "split" && tableHandle}
          <CsvTable text={buf.text} onPick={view === "split" ? pick : undefined} className="min-w-0 flex-1" />
        </div>
      )}
    </div>
  );
});

export function TextsView({ request }: { request?: TextsRequest | null }) {
  const [bufs, setBufs] = useState<Buffer[]>([]);
  const [activeId, setActiveId] = useState<string | null>(() => {
    try {
      return localStorage.getItem(ACTIVE);
    } catch {
      return null;
    }
  });
  const [loaded, setLoaded] = useState(false);
  const [changedOutside, setChangedOutside] = useState<string | null>(null);
  const [cursor, setCursor] = useState<Cursor>({ line: 1, col: 1, sel: null, pos: 0 });
  const [wrap, setWrap] = useState(() => {
    try {
      return localStorage.getItem("connector:texts:wrap") === "1";
    } catch {
      return false;
    }
  });
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [quick, setQuick] = useState<{ q: string; files: string[]; i: number } | null>(null);
  const [dropping, setDropping] = useState(false);
  const view = useRef<EditorView | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const rootWidth = useWidth(root);
  const closed = useRef<Buffer[]>([]);
  /** The tab whose «Versioni» are shown beside the editors. */
  const [versionsOf, setVersionsOf] = useState<string | null>(null);
  const [versionsStamp, setVersionsStamp] = useState(0);
  const bufsRef = useRef(bufs);
  bufsRef.current = bufs;
  useEffect(() => {
    if (loaded) setShownTexts({ bufs, active: activeId });
  }, [bufs, activeId, loaded]);
  useEffect(() => () => setShownTexts(null), []);

  // Panes («Dividi», as in the Terminale): a grid; pane 0 = activeId, the others = slots.
  const ls = (k: string, d: string) => {
    try {
      return localStorage.getItem(k) ?? d;
    } catch {
      return d;
    }
  };
  const store = (k: string, v: string) => {
    try {
      localStorage.setItem(k, v);
    } catch {
      /* not persisted */
    }
  };
  // Before the grid: «connector:texts:split» with two panes, side by side or one above the other.
  const grid = useSplitGrid("connector:texts:grid", { initial: () => (ls("connector:texts:split", "0") === "1" ? (ls("connector:texts:orientation", "v") === "v" ? { rows: 1, cols: 2 } : { rows: 2, cols: 1 }) : { rows: 1, cols: 1 }) });
  const [slots, setSlotsState] = useState<string[]>(() => {
    try {
      const v = JSON.parse(ls("connector:texts:slots", "null")) as unknown;
      if (Array.isArray(v)) return v.filter((x): x is string => typeof x === "string");
    } catch {
      /* none */
    }
    const r = ls("connector:texts:right", "");
    return r ? [r] : [];
  });
  const [focusedSlot, setFocusedSlot] = useState(0);
  const panes = useRef<HTMLDivElement>(null);
  const setSlots = (s: string[]) => (setSlotsState(s), store("connector:texts:slots", JSON.stringify(s)));
  const left = bufs.find((b) => b.id === activeId) ?? bufs[0] ?? null;
  const paneCount = left ? grid.count : 1;
  const multi = paneCount > 1;
  // The other panes may show the same text as the first one (two points of the same file).
  const paneIds: string[] = left ? [left.id, ...Array.from({ length: paneCount - 1 }, (_, i) => (bufs.some((b) => b.id === slots[i]) ? slots[i] : left.id))] : [];
  const focusSlot = Math.min(focusedSlot, paneCount - 1);
  const active = bufs.find((b) => b.id === paneIds[focusSlot]) ?? left;
  /** Tabs to write to the local store at the next flush (only those that changed). */
  const pending = useRef(new Set<string>());
  const update = useCallback((id: string, patch: Partial<Buffer>) => {
    pending.current.add(id);
    setBufs((bs) => bs.map((b) => (b.id === id ? { ...b, ...patch } : b)));
  }, []);
  const onEdit = useCallback((id: string, text: string) => update(id, { text }), [update]);
  const activeText = active && fileType(active.lang).table ? active.text : null;
  const csvAt = useMemo(() => (activeText ? { ...csvFieldAt(activeText, cursor.pos), sep: sepName(detectSeparator(activeText.slice(0, 64_000))) } : null), [activeText, cursor.pos]);

  // Tabs reordered by dragging, like the terminal's (pointer events: HTML drag and drop is unreliable in the webview).
  const tabDrag = useRef<{ id: string; x0: number; moved: boolean } | null>(null);
  const [dragTab, setDragTab] = useState<string | null>(null);
  const onTabPointerDown = (e: React.PointerEvent, id: string) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button, input")) return;
    tabDrag.current = { id, x0: e.clientX, moved: false };
    const move = (ev: PointerEvent) => {
      const d = tabDrag.current;
      if (!d) return;
      if (!d.moved && Math.abs(ev.clientX - d.x0) < 5) return;
      d.moved = true;
      setDragTab(d.id);
      const over = (document.elementFromPoint(ev.clientX, ev.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-text-tab]")?.dataset.textTab;
      if (!over || over === d.id) return;
      setBufs((bs) => {
        const from = bs.findIndex((b) => b.id === d.id);
        const to = bs.findIndex((b) => b.id === over);
        if (from < 0 || to < 0) return bs;
        const next = [...bs];
        next.splice(to, 0, next.splice(from, 1)[0]);
        return next;
      });
      // Every tab's position is saved again.
      pending.current.add("*");
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setDragTab(null);
      // The click that ends a drag does not activate the tab.
      if (tabDrag.current?.moved) setTimeout(() => (tabDrag.current = null), 0);
      else tabDrag.current = null;
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  const onView = useCallback((v: EditorView | null) => (view.current = v), []);
  const setLeftId = (id: string) => {
    setActiveId(id);
    store(ACTIVE, id);
  };
  /** Shows a tab in the focused pane (also when another pane shows it: same file in both). */
  const activate = (id: string) => {
    if (focusSlot === 0) return setLeftId(id);
    const next = paneIds.slice(1);
    next[focusSlot - 1] = id;
    setSlots(next);
  };
  const onFocusPane = useCallback((slot: number) => setFocusedSlot(slot), []);
  // «In corso» (Home, ⌘K): the texts open, the unsaved ones marked.
  usePublishOpen(
    "texts",
    bufs.map((b) => ({
      tab: b.id,
      icon: "text",
      title: tabName(b),
      detail: b.path ? dirName(b.path).replace(/^\/Users\/[^/]+/, "~") : undefined,
      status: isDirty(b) ? ("dirty" as const) : undefined,
      statusText: isDirty(b) ? "Modifiche non salvate" : undefined,
      focus: () => activate(b.id),
    })),
    active?.id ?? null,
  );

  // ---------- persistence (hot exit): every tab with its unsaved text ----------
  // Unchanged files are stored without their text and read again from disk at the next start;
  // untitled texts and unsaved changes are stored in full.
  useEffect(() => {
    invoke<(Buffer & { text: string | null; saved: string | null })[]>("texts_list").then(
      async (list) => {
        const out: Buffer[] = [];
        for (const b of list.filter((x) => x && x.id)) {
          if (b.text !== null && b.saved !== null) {
            out.push(b as Buffer);
            continue;
          }
          try {
            const f = await fsApi.readText(FS, b.path!, 20_000_000);
            const crlf = f.text.includes("\r\n");
            const t = crlf ? f.text.replace(/\r\n/g, "\n") : f.text;
            out.push({ ...b, text: t, saved: t, modified: f.modified, crlf });
          } catch {
            /* the file is gone: the tab is dropped */
            void invoke("texts_delete", { id: b.id }).catch(() => {});
          }
        }
        setBufs(out);
        setLoaded(true);
      },
      () => setLoaded(true),
    );
  }, []);
  const flush = useCallback(() => {
    const ids = pending.current;
    pending.current = new Set();
    const saves: Promise<unknown>[] = [];
    bufsRef.current.forEach((b, i) => {
      if (!ids.has(b.id) && !ids.has("*")) return;
      const data = isDirty(b) || !b.path ? b : { ...b, text: null, saved: null };
      saves.push(
        invoke("texts_save", { id: b.id, ord: i, data }).catch((e) => {
          // Not lost silently: saved again at the next change (or when this window takes Testi back).
          pending.current.add(b.id);
          console.warn(`texts_save ${b.id}: ${toAppError(e).message}`);
        }),
      );
    });
    return Promise.all(saves);
  }, []);
  // Another window takes Testi (⌘⇧N): every tab saved before it loads them.
  useEffect(() => {
    setTextsFlusher(() => {
      pending.current = new Set(["*"]);
      return flush();
    });
    return () => setTextsFlusher(null);
  }, [flush]);
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    if (!loaded) return;
    if (saveTimer.current) clearTimeout(saveTimer.current);
    saveTimer.current = setTimeout(flush, 800);
  }, [bufs, loaded, flush]);
  useEffect(() => {
    const now = () => document.visibilityState === "hidden" && flush();
    document.addEventListener("visibilitychange", now);
    window.addEventListener("beforeunload", flush);
    return () => {
      document.removeEventListener("visibilitychange", now);
      window.removeEventListener("beforeunload", flush);
    };
  }, [flush]);

  // ---------- open / new / save ----------
  const untitledName = () => {
    let n = 1;
    while (bufsRef.current.some((b) => !b.path && b.name === `Senza titolo ${n}`)) n++;
    return `Senza titolo ${n}`;
  };
  const newText = useCallback(() => {
    const b: Buffer = { id: crypto.randomUUID(), path: null, name: untitledName(), text: "", saved: "", lang: "text", modified: null };
    pending.current.add("*");
    setBufs((bs) => [...bs, b]);
    activate(b.id);
  }, []);
  /** A new unsaved text with this content (Claude Code's `open_text`). */
  const newTextWith = useCallback((text: string, name?: string) => {
    const b: Buffer = { id: crypto.randomUUID(), path: null, name: name?.trim() || untitledName(), text, saved: "", lang: preferredType(name?.trim() || "", text.slice(0, 200).split("\n")[0]), modified: null };
    pending.current.add("*");
    setBufs((bs) => [...bs, b]);
    activate(b.id);
  }, []);

  const openPath = useCallback(async (path: string) => {
    const already = bufsRef.current.find((b) => b.path === path);
    if (already) return activate(already.id);
    try {
      const f = await fsApi.readText(FS, path, 20_000_000);
      if (f.binary) return notify(`${baseName(path)} non è un file di testo`, "err");
      if (f.truncated) return notify(`${baseName(path)} è troppo grande per i Testi (oltre 20 MB): aprilo dai File`, "err");
      const crlf = f.text.includes("\r\n");
      const text = crlf ? f.text.replace(/\r\n/g, "\n") : f.text;
      const b: Buffer = { id: crypto.randomUUID(), path, name: baseName(path), text, saved: text, lang: preferredType(baseName(path), text.slice(0, 200).split("\n")[0]), modified: f.modified, crlf };
      pending.current.add("*");
      setBufs((bs) => [...bs, b]);
      activate(b.id);
      pushRecent(path);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  }, []);

  const openFiles = async () => {
    const r = await openDialog({ multiple: true, title: "Apri nei Testi", defaultPath: active?.path ? dirName(active.path) : undefined });
    for (const p of r ? (Array.isArray(r) ? r : [r]) : []) await openPath(p);
  };

  const save = async (b: Buffer | null, as = false) => {
    if (!b) return;
    let path = b.path;
    if (!path || as) {
      const chosen = await saveDialog({ title: as ? "Salva con nome" : "Salva il testo", defaultPath: path ?? `${tabName(b).replace(/[/:\\]/g, "-")}${b.lang === "text" ? ".txt" : ""}` });
      if (!chosen) return;
      path = chosen;
    }
    try {
      // Changed on disk since it was read here (git checkout, another editor): ask before overwriting.
      if (path === b.path && b.modified != null) {
        const st = await fsApi.stat(FS, path).catch(() => null);
        if (st?.modified != null && st.modified !== b.modified) {
          const ok = await confirmDialog({ title: `${b.name} è cambiato sul disco`, body: "Il file è stato modificato fuori da Skipper dopo che l'hai aperto. Salvando, quelle modifiche vanno perse (restano nella Cronologia del file).", confirmLabel: "Sovrascrivi", danger: true });
          if (!ok) return setChangedOutside(b.id);
        }
      }
      const crlf = !!b.crlf && path === b.path;
      const out = (t: string) => (crlf ? t.replace(/\n/g, "\r\n") : t);
      await fsApi.writeText(FS, path, out(b.text), path === b.path ? out(b.saved) : undefined);
      const st = await fsApi.stat(FS, path).catch(() => null);
      const name = baseName(path);
      update(b.id, { path, name, saved: b.text, modified: st?.modified ?? null, lang: b.path === path ? b.lang : preferredType(name, b.text.split("\n")[0]) });
      pushRecent(path);
      notify(`Salvato ${path}`);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };

  const close = (b: Buffer) => closeMany([b.id]);
  /** Closes several tabs at once (one question for all the unsaved ones). */
  const closeMany = async (ids: string[], onePane = false) => {
    const going = bufsRef.current.filter((x) => ids.includes(x.id));
    if (!going.length) return;
    const dirty = going.filter(isDirty);
    if (dirty.length) {
      const b = going[0];
      const ask =
        going.length === 1
          ? { title: `Chiudere ${tabName(b)}?`, body: b.path ? "Le modifiche non salvate vanno perse." : "Il testo non è mai stato salvato e va perso." }
          : { title: `Chiudere ${going.length} testi?`, body: `${dirty.length === 1 ? "Ha modifiche non salvate" : "Hanno modifiche non salvate"}: ${dirty.map(tabName).join(", ")}.` };
      ask.body += " Per 30 giorni lo ritrovi in Altro → Testi chiusi di recente.";
      if (!(await confirmDialog({ ...ask, confirmLabel: "Chiudi senza salvare", danger: true }))) return;
    }
    const i = bufsRef.current.findIndex((x) => ids.includes(x.id));
    const rest = bufsRef.current.filter((x) => !ids.includes(x.id));
    pending.current.add("*");
    setBufs(rest);
    for (const b of going) {
      void invoke("texts_delete", { id: b.id }).catch(() => {});
      if (b.path) closed.current.push(b);
    }
    // Every pane that showed one goes to a text not on screen (or to the nearest one).
    const shown = new Set(paneIds.filter((x) => !ids.includes(x)));
    const repl = rest.find((x) => !shown.has(x.id)) ?? rest[Math.min(i, rest.length - 1)];
    if (!repl) return grid.setShape({ rows: 1, cols: 1 });
    // «Chiudi le altre»: back to one pane with the text that stays.
    if (onePane) {
      setLeftId(repl.id);
      setSlots([]);
      setFocusedSlot(0);
      return grid.setShape({ rows: 1, cols: 1 });
    }
    if (left && ids.includes(left.id)) setLeftId(repl.id);
    if (paneIds.slice(1).some((x) => ids.includes(x))) setSlots(paneIds.slice(1).map((x) => (ids.includes(x) ? repl.id : x)));
  };
  /** A copy not saved yet, next to it. */
  const duplicate = (b: Buffer) => {
    const c: Buffer = { id: crypto.randomUUID(), path: null, name: `${b.name} copia`, text: b.text, saved: "", lang: b.lang, modified: null };
    pending.current.add("*");
    setBufs((bs) => {
      const k = bs.findIndex((x) => x.id === b.id);
      return [...bs.slice(0, k + 1), c, ...bs.slice(k + 1)];
    });
    activate(c.id);
  };
  const reload = async (b: Buffer) => {
    if (!b.path) return;
    if (isDirty(b) && !(await confirmDialog({ title: `Ricaricare ${b.name} dal disco?`, body: "Le modifiche non salvate vanno perse.", confirmLabel: "Ricarica", danger: true }))) return;
    try {
      const f = await fsApi.readText(FS, b.path, 20_000_000);
      const crlf = f.text.includes("\r\n");
      const t = crlf ? f.text.replace(/\r\n/g, "\n") : f.text;
      update(b.id, { text: t, saved: t, modified: f.modified, crlf });
      if (changedOutside === b.id) setChangedOutside(null);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  /** «Dividi»: the new panes show the focused text (like Sublime); another tab is chosen by clicking it. */
  const splitTo = (s: GridShape) => {
    if (!left || !active) return;
    const n = cellCount(s);
    if (n === 1) {
      if (focusSlot > 0) setLeftId(active.id);
      setSlots([]);
      grid.setShape(s);
      return setFocusedSlot(0);
    }
    const from = grid.shape;
    const placed = remapPanes(paneIds, from, s);
    const firstNew = placed.indexOf(null);
    setSlots(placed.slice(1).map((x) => x ?? active.id));
    grid.setShape(s);
    const kept = remapIndex(focusSlot, from, s);
    setFocusedSlot(n > paneCount && firstNew >= 0 ? firstNew : Math.max(0, kept));
  };
  /** Tab menu «Apri a destra / sotto / Nel pannello»: the text into that pane, which becomes the active one. */
  const openInPane = (id: string, how: PaneTarget) => {
    if (!left) return;
    let shape = grid.shape;
    let slot: number;
    let placed: (string | null)[] = paneIds;
    if (typeof how === "number") slot = how;
    else {
      const g = grow(shape, how);
      if (!g) return;
      placed = remapPanes(paneIds, shape, g.shape).map((x) => x ?? active?.id ?? left.id);
      shape = g.shape;
      slot = g.slot;
    }
    const next = [...placed];
    next[slot] = id;
    if (slot === 0) setLeftId(id);
    setSlots(next.slice(1).map((x) => x ?? left.id));
    if (shape !== grid.shape) grid.setShape(shape);
    setFocusedSlot(slot);
  };
  /** «Salva come nota»: a note with the text (code in a fenced block), opened in Note; the tab stays as it is. */
  const saveAsNote = async (b: Buffer) => {
    if (!b.text.trim()) return notify("Il testo è vuoto", "warn");
    const plain = b.lang === "text" || b.lang === "markdown";
    // An untitled text is named by its first line: that line becomes the title, not repeated in the body.
    const text = !b.path && plain ? b.text.replace(/^[^\n]*\n?/, "").replace(/^\n+/, "") : b.text;
    const body = plain ? text : `\`\`\`${b.lang}\n${text.replace(/\n$/, "")}\n\`\`\``;
    try {
      const n = await notesApi.save({ ...emptyNote("note"), title: tabName(b), body });
      putNote(n);
      openNotes({ select: n.id });
      notify(`Salvato nelle Note: «${tabName(b)}»`);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };

  const tabMenu = (b: Buffer, e: React.MouseEvent) => {
    e.preventDefault();
    const k = bufs.findIndex((x) => x.id === b.id);
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: "Salva", hint: "⌘S", disabled: !isDirty(b) && !!b.path, onClick: () => void save(b) },
        { label: "Salva con nome…", hint: "⇧⌘S", onClick: () => void save(b, true) },
        { label: "Duplica", hint: "Una copia non salvata, accanto", onClick: () => duplicate(b) },
        { label: "Salva come nota", hint: "Lo trovi nelle Note, con ⌘K e i promemoria", onClick: () => void saveAsNote(b) },
        "sep",
        ...paneMenuItems(left ? grid.shape : { rows: 1, cols: 1 }, paneIds, b.id, (how) => openInPane(b.id, how)),
        "sep",
        ...fileItems(b),
        ...(b.path ? [{ label: "Ricarica dal disco", onClick: () => void reload(b) }] : []),
        "sep",
        { label: "Chiudi", hint: "⌘W", onClick: () => void close(b) },
        { label: "Chiudi le altre", disabled: bufs.length < 2, onClick: () => void closeMany(bufs.filter((x) => x.id !== b.id).map((x) => x.id), true) },
        { label: "Chiudi quelle a destra", disabled: k === bufs.length - 1, onClick: () => void closeMany(bufs.slice(k + 1).map((x) => x.id)) },
        { label: "Riapri l'ultimo chiuso", hint: "⇧⌘T", disabled: !closed.current.length, onClick: reopenClosed },
        { label: "Testi chiusi di recente…", onClick: () => void trashMenu({ x: e.clientX, y: e.clientY }) },
        "sep",
        { label: "Versioni…", hint: "I testi precedenti, da confrontare e ripristinare", onClick: () => setVersionsOf(b.id) },
      ],
    });
  };
  /** «Testi chiusi di recente»: untitled texts and unsaved changes closed in the last 30 days. */
  const trashMenu = async (at: { x: number; y: number }) => {
    try {
      const t = (await versionsApi.trash("text")).filter((v) => !bufsRef.current.some((b) => b.id === v.itemId));
      const items: MenuItem[] = [{ header: "Chiusi senza salvare negli ultimi 30 giorni: clic per riaprire" }];
      if (!t.length) items.push({ label: "Nessun testo chiuso senza salvare", disabled: true });
      for (const v of t) items.push({ key: String(v.id), label: `${v.title || "Senza titolo"} · ${whenLabel(new Date(v.ts).toISOString())}`, onClick: () => void reopenTrashed(v.id) });
      if (t.length)
        items.push("sep", {
          label: "Svuota: elimina definitivamente…",
          onClick: async () => {
            if (!(await confirmDialog({ title: `Eliminare definitivamente ${t.length === 1 ? "1 testo" : `${t.length} testi`}?`, body: "I testi chiusi e le loro versioni vengono cancellati da questo Mac.", confirmLabel: "Elimina", danger: true }))) return;
            await versionsApi.remove("text", { trash: true }).then(() => notify("Testi chiusi cancellati"), (e) => notify(toAppError(e).message, "err"));
          },
        });
      setMenu({ ...at, items });
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  /** Back as a tab with the same id (so it leaves the trash): on its file, if it had one and it is still there. */
  const reopenTrashed = async (versionId: number) => {
    try {
      const v = await versionsApi.read(versionId);
      const m = (v.meta ?? {}) as { path?: string | null; name?: string; lang?: string; crlf?: boolean };
      let b: Buffer = { id: v.itemId, path: null, name: m.name || untitledName(), text: v.body, saved: "", lang: m.lang || "text", modified: null };
      if (m.path) {
        const f = await fsApi.readText(FS, m.path, 20_000_000).catch(() => null);
        if (f && !f.binary && !f.truncated) {
          const crlf = f.text.includes("\r\n");
          b = { ...b, path: m.path, name: baseName(m.path), saved: crlf ? f.text.replace(/\r\n/g, "\n") : f.text, modified: f.modified, crlf };
        } else b = { ...b, name: baseName(m.path) };
      }
      pending.current.add("*");
      setBufs((bs) => [...bs.filter((x) => x.id !== b.id), b]);
      activate(b.id);
      notify(`Riaperto ${tabName(b)}`);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  /** The tab's file in its Cronologia (versions written over by Skipper), beside the tab's own. */
  const fileVersions = (b: Buffer) =>
    b.path
      ? async (): Promise<VersionEntry[]> =>
          (await fsApi.historyList(FS, b.path!)).map((f) => ({ key: `f${f.id}`, ts: new Date(f.savedAt).getTime(), label: "file su disco, prima di un salvataggio", size: f.size, read: () => fsApi.historyRead(f.id).then((t) => t.replace(/\r\n/g, "\n")) }))
      : undefined;
  const reopenClosed = () => {
    const b = closed.current.pop();
    if (b?.path) void openPath(b.path);
  };

  // A file changed on disk while open: reloaded if untouched here, otherwise asked.
  const checkOutside = useCallback(async (b: Buffer | null) => {
    if (!b?.path) return setChangedOutside(null);
    const st = await fsApi.stat(FS, b.path).catch(() => null);
    if (!st) return setChangedOutside(null);
    if (b.modified != null && st.modified != null && st.modified !== b.modified) {
      if (!isDirty(b)) {
        const f = await fsApi.readText(FS, b.path, 20_000_000).catch(() => null);
        if (f && !f.binary && !f.truncated) {
          const crlf = f.text.includes("\r\n");
          const t = crlf ? f.text.replace(/\r\n/g, "\n") : f.text;
          update(b.id, { text: t, saved: t, modified: f.modified, crlf });
          notify(`${b.name} ricaricato: era stato modificato fuori da Skipper`, "info");
        }
      } else setChangedOutside(b.id);
    } else setChangedOutside(null);
  }, []);
  useEffect(() => {
    if (loaded) void checkOutside(active);
  }, [active?.id, loaded]); // eslint-disable-line react-hooks/exhaustive-deps
  // Also when coming back to Testi from another view of the same window (e.g. after a git checkout in the terminal).
  const lastCheck = useRef(0);
  useEffect(() => {
    const on = () => {
      if (Date.now() - lastCheck.current < 2000) return;
      lastCheck.current = Date.now();
      void checkOutside(bufsRef.current.find((b) => b.id === activeId) ?? null);
    };
    const el = root.current;
    window.addEventListener("focus", on);
    el?.addEventListener("focusin", on);
    return () => {
      window.removeEventListener("focus", on);
      el?.removeEventListener("focusin", on);
    };
  }, [activeId, checkOutside]);

  // ---------- requests from outside ----------
  const lastReq = useRef(0);
  useEffect(() => {
    if (!loaded || !request || request.n === lastReq.current) return;
    lastReq.current = request.n;
    if (request.create) newText();
    if (request.content !== undefined) newTextWith(request.content, request.name);
    for (const p of request.paths ?? []) void openPath(p);
  }, [request, loaded, newText, newTextWith, openPath]);

  // ---------- formatting, tools ----------
  const format = async () => {
    const v = view.current;
    const type = active && fileType(active.lang);
    if (!v || !type?.format) return;
    const text = v.state.doc.toString();
    try {
      const out = await formatText(text, type.format, detectIndent(text));
      if (out !== text) v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: out } });
      notify(out === text ? "Già formattato" : `Formattato come ${type.label}: ⌘Z per annullare`);
    } catch (e) {
      notify(`Non formattabile: ${(e as FormatError).message ?? String(e)}`, "err");
    }
  };
  const toolsMenu = (e: React.MouseEvent) =>
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        {
          key: "reindent",
          label: "Rientra righe (⌥⌘\\)",
          hint: "Rimette a posto il rientro delle righe selezionate (o di quella del cursore) secondo il linguaggio",
          onClick: () => {
            const v = view.current;
            if (!v) return;
            const before = v.state.doc;
            indentSelection(v);
            v.focus();
            if (!v.state.doc.eq(before)) return;
            if (active?.lang === "text") notify("«Testo» non ha regole di rientro: scegli il linguaggio in fondo a destra (per esempio JSON), poi Rientra righe");
            else notify("Niente da spostare: il rientro segue già il linguaggio");
          },
        },
        "sep" as const,
        ...TOOL_MENU.map((id) =>
        id === null
          ? ("sep" as const)
          : {
              key: id,
              label: TOOLS[id].label,
              onClick: () => {
                if (!view.current) return;
                try {
                  applyTool(view.current, id);
                } catch (err) {
                  notify(`${TOOLS[id].label}: ${err instanceof Error ? err.message : String(err)}`, "err");
                }
              },
            },
        ),
      ],
    });

  // ---------- ⌘P: open buffers, recent files, files next to the active one ----------
  const openQuick = async () => {
    const files = new Set<string>(readRecent());
    if (active?.path) {
      try {
        for (const e of await fsApi.list(FS, dirName(active.path))) if (!e.dir) files.add(e.path);
      } catch {
        /* folder not readable */
      }
    }
    setQuick({ q: "", files: [...files], i: 0 });
  };
  const quickItems = useMemo(() => {
    if (!quick) return [];
    const items = [...bufs.map((b) => ({ key: `b:${b.id}`, label: tabName(b), hint: b.path ?? "non salvato", run: () => activate(b.id) })), ...quick.files.filter((p) => !bufs.some((b) => b.path === p)).map((p) => ({ key: p, label: baseName(p), hint: p, run: () => void openPath(p) }))];
    return items
      .map((it) => ({ it, s: fuzzy(quick.q, `${it.hint} ${it.label}`) }))
      .filter((x): x is { it: (typeof items)[number]; s: number } => x.s !== null)
      .sort((a, b) => a.s - b.s)
      .slice(0, 40)
      .map((x) => x.it);
  }, [quick, bufs, openPath]);

  // ---------- keys (only while Testi is on screen, and not while working in the other pane) ----------
  const actions = useRef({ newText, openFiles, save, active, openQuick, reopenClosed, format, close, splitTo });
  actions.current = { newText, openFiles, save, active, openQuick, reopenClosed, format, close, splitTo };
  const activeSide = useActiveSide();
  const sideRef = useRef(activeSide);
  sideRef.current = activeSide;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!ownsKeys(root.current, sideRef.current)) return;
      if (e.altKey && e.shiftKey && !e.metaKey && !e.ctrlKey && e.code === "KeyF") return void (e.preventDefault(), actions.current.format());
      if ((e.metaKey || e.ctrlKey) && e.altKey && /^Digit[123]$/.test(e.code)) return void (e.preventDefault(), actions.current.splitTo({ rows: 1, cols: Number(e.code.slice(5)) }));
      if (!(e.metaKey || e.ctrlKey) || e.altKey) return;
      const k = e.key.toLowerCase();
      const a = actions.current;
      const run = (f: () => void) => (e.preventDefault(), e.stopPropagation(), f());
      if (k === "n" && !e.shiftKey) run(a.newText);
      else if (k === "o" && !e.shiftKey) run(() => void a.openFiles());
      else if (k === "s") run(() => void a.save(a.active, e.shiftKey));
      else if (k === "p" && !e.shiftKey) run(() => void a.openQuick());
      else if (k === "t" && e.shiftKey) run(a.reopenClosed);
      else if (k === "w" && !e.shiftKey && a.active) run(() => void a.close(a.active!));
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  // ---------- files dragged from the Finder ----------
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    const inside = (x: number, y: number) => elementAtDrop(x, y, root.current) != null;
    try {
      getCurrentWebview()
        .onDragDropEvent((ev) => {
          const p = ev.payload;
          if (p.type === "enter" || p.type === "over") setDropping(inside(p.position.x, p.position.y));
          else if (p.type === "leave") setDropping(false);
          else if (p.type === "drop") {
            setDropping(false);
            if (inside(p.position.x, p.position.y)) for (const path of p.paths) void openPath(path);
          }
        })
        .then((u) => (cancelled ? u() : (unlisten = u)))
        .catch(() => {});
    } catch {
      /* not running inside Tauri */
    }
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [openPath]);

  const type = active ? fileType(active.lang) : null;
  const versionsShown = versionsOf ? (bufs.find((b) => b.id === versionsOf) ?? null) : null;
  const moreMenu = (e: React.MouseEvent) =>
    active &&
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: "Salva con nome…", hint: "⇧⌘S", onClick: () => void save(active, true) },
        { label: "Salva come nota", hint: "Lo trovi nelle Note, con ⌘K e i promemoria", onClick: () => void saveAsNote(active) },
        { label: "Riapri l'ultimo chiuso", hint: "⇧⌘T", disabled: !closed.current.length, onClick: reopenClosed },
        { label: "Testi chiusi di recente…", onClick: () => void trashMenu({ x: e.clientX, y: e.clientY }) },
        { label: "Versioni…", hint: "I testi precedenti, da confrontare e ripristinare", onClick: () => setVersionsOf(active.id) },
        "sep",
        ...fileItems(active),
      ],
    });
  /** Where the file is (Testi's «Altro» and the tab menu). */
  function fileItems(b: Buffer): MenuItem[] {
    const path = b.path;
    return path
      ? [
          { label: "Apri il terminale nella sua cartella", onClick: () => navigate({ type: "terminal", connId: FS, cwd: dirName(path) }) },
          { label: "Mostra nei File", onClick: () => navigate({ type: "files", connId: FS, path: dirName(path) }) },
          { label: "Copia il percorso", onClick: () => void navigator.clipboard.writeText(path) },
        ]
      : [{ label: "Non ancora salvato su disco", disabled: true }];
  }

  return (
    <div ref={root} className={`relative flex h-full min-h-0 flex-col ${dropping ? "ring-2 ring-sky-500 ring-inset" : ""}`}>
      {/* @container: in a narrow pane (Affianca) the buttons show only their icons, the tabs keep the room. */}
      <div className="@container flex items-center gap-1 border-b border-zinc-200 px-2 py-1 text-xs dark:border-zinc-800">
        <div className="flex min-w-24 flex-1 items-center gap-0.5 overflow-x-auto" onDoubleClick={(e) => e.target === e.currentTarget && newText()}>
          {bufs.map((b) => (
            <div
              key={b.id}
              data-text-tab={b.id}
              onPointerDown={(e) => onTabPointerDown(e, b.id)}
              className={`group flex shrink-0 cursor-default items-center gap-1 rounded px-2 py-0.5 ${dragTab === b.id ? "opacity-60 ring-1 ring-sky-500" : ""} ${b.id === active?.id ? "bg-zinc-200 font-medium dark:bg-zinc-800" : paneIds.includes(b.id) ? "font-medium hover:bg-zinc-100 dark:hover:bg-zinc-800/60" : "text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800/60"}`}
              onClick={() => !tabDrag.current?.moved && activate(b.id)}
              onAuxClick={(e) => e.button === 1 && void close(b)}
              onContextMenu={(e) => tabMenu(b, e)}
              title={`${b.path ?? "Testo non ancora salvato"} · trascina per spostarla · tasto destro: altre azioni`}
            >
              <FileText className="size-3 opacity-60" />
              <span className={`max-w-48 truncate ${b.path ? "" : "italic"}`}>{tabName(b)}</span>
              {isDirty(b) && <span className="text-sky-600" aria-label="modificato">●</span>}
              {multi && paneIds.includes(b.id) && (
                <span className="text-[10px] text-zinc-400" title="Pannelli in cui è aperto">
                  {paneIds.flatMap((x, k) => (x === b.id ? [k + 1] : [])).join(",")}
                </span>
              )}
              <button className="rounded p-0.5 opacity-50 hover:bg-zinc-300 hover:opacity-100 dark:hover:bg-zinc-700" onClick={(e) => (e.stopPropagation(), void close(b))} title="Chiudi (⌘W, o clic centrale sulla scheda)">
                <X className="size-3" />
              </button>
            </div>
          ))}
          <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={newText} title="Nuovo testo (⌘N)">
            <Plus className="size-3.5" />
          </button>
        </div>
        <button className="btn px-2 py-0.5 text-xs" onClick={() => void openFiles()} title="Apri file del Mac (⌘O) · anche trascinandoli qui dal Finder">
          <FolderOpen className="size-3.5" /> <span className="hidden @2xl:inline">Apri…</span>
        </button>
        <button className="btn px-2 py-0.5 text-xs" onClick={() => void openQuick()} title="Apri veloce: schede, file recenti, file della stessa cartella (⌘P)">
          <Search className="size-3.5" /> <span className="hidden @2xl:inline">⌘P</span>
        </button>
        <button className="btn btn-primary px-2 py-0.5 text-xs" disabled={!active || (!isDirty(active) && !!active.path)} onClick={() => void save(active)} title="Salva (⌘S) · Salva con nome ⇧⌘S">
          <Save className="size-3.5" /> <span className="hidden @2xl:inline">Salva</span>
        </button>
        {type?.format && (
          <button className="btn px-2 py-0.5 text-xs" onClick={() => void format()} title={`Riformatta come ${type.label} (⇧⌥F); ⌘Z per annullare`}>
            <AlignLeft className="size-3.5" /> <span className="hidden @2xl:inline">Formatta</span>
          </button>
        )}
        <button className="btn px-2 py-0.5 text-xs" disabled={!active} onClick={toolsMenu} title="Ordina righe, togli duplicati, maiuscole/minuscole, Base64, URL, JSON…">
          <Wand2 className="size-3.5" /> <span className="hidden @2xl:inline">Strumenti</span>
        </button>
        <SplitButton shape={left ? grid.shape : { rows: 1, cols: 1 }} disabled={!bufs.length} onPick={splitTo} compact hint="⌥⌘1 uno, ⌥⌘2 due, ⌥⌘3 tre affiancati" />
        <button
          className={`rounded p-1 ${wrap ? "bg-zinc-200 dark:bg-zinc-800" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
          title="A capo automatico"
          onClick={() => {
            setWrap(!wrap);
            try {
              localStorage.setItem("connector:texts:wrap", wrap ? "0" : "1");
            } catch {
              /* not persisted */
            }
          }}
        >
          <WrapText className="size-3.5" />
        </button>
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" disabled={!active} onClick={moreMenu} title="Altro">
          <MoreHorizontal className="size-3.5" />
        </button>
        <HelpButton topic="questo-mac#testi" />
      </div>
      {active && changedOutside === active.id && (
        <div className="flex items-center gap-2 bg-amber-50 px-3 py-1 text-xs text-amber-900 dark:bg-amber-950/50 dark:text-amber-200">
          <span className="flex-1">{active.name} è stato modificato fuori da Skipper, e qui ci sono modifiche non salvate.</span>
          <button
            className="btn px-2 py-0.5 text-xs"
            onClick={() =>
              void fsApi.readText(FS, active.path!, 20_000_000).then((f) => {
                const crlf = f.text.includes("\r\n");
                const t = crlf ? f.text.replace(/\r\n/g, "\n") : f.text;
                update(active.id, { text: t, saved: t, modified: f.modified, crlf });
                setChangedOutside(null);
              })
            }
          >
            Ricarica dal disco
          </button>
          <button className="btn px-2 py-0.5 text-xs" onClick={() => (void fsApi.stat(FS, active.path!).then((st) => update(active.id, { modified: st?.modified ?? null })), setChangedOutside(null))}>
            Tieni le mie
          </button>
        </div>
      )}
      <div className={`relative flex min-h-0 ${bufs.length ? "flex-1" : ""}`}>
      <div ref={panes} className="relative min-h-0 min-w-0 flex-1" style={gridStyle(left ? grid : { colFr: [100], rowFr: [100] })}>
        {bufs.map((b) => {
          const slot = paneIds.indexOf(b.id);
          return (
            <TabEditor
              key={b.id}
              buf={b}
              slot={slot < 0 ? null : slot}
              cell={slot < 0 ? undefined : cellStyle(slot, grid.shape)}
              focused={slot >= 0 && slot === focusSlot}
              ring={multi && slot >= 0 && slot === focusSlot}
              wrap={wrap}
              onChange={onEdit}
              onView={onView}
              onCursor={setCursor}
              onFocusPane={onFocusPane}
            />
          );
        })}
        {/* The same text in more panes: another editor of it for each pane after the first. */}
        {paneIds.map((id, k) => {
          const b = paneIds.indexOf(id) !== k ? bufs.find((x) => x.id === id) : undefined;
          return (
            b && (
              <TabEditor
                key={`${b.id}#${k}`}
                buf={b}
                slot={k}
                cell={cellStyle(k, grid.shape)}
                focused={k === focusSlot}
                ring={k === focusSlot}
                wrap={wrap}
                onChange={onEdit}
                onView={onView}
                onCursor={setCursor}
                onFocusPane={onFocusPane}
              />
            )
          );
        })}
        {multi && <GridLines grid={grid} container={panes} />}
      </div>
      {versionsShown && (
        <VersionsPanel
          kind="text"
          itemId={versionsShown.id}
          name={versionsShown.path ? baseName(versionsShown.path) : `testo.${versionsShown.lang === "text" ? "txt" : versionsShown.lang}`}
          current={versionsShown.text}
          stamp={versionsStamp}
          extra={fileVersions(versionsShown)}
          onRestore={async (_e, body) => {
            const b = bufsRef.current.find((x) => x.id === versionsShown.id);
            if (!b) return;
            await versionsApi.keep("text", b.id, tabName(b), b.text, { path: b.path, name: b.name, lang: b.lang, crlf: b.crlf });
            update(b.id, { text: body });
            setVersionsStamp((n) => n + 1);
          }}
          onClose={() => setVersionsOf(null)}
          overlay={rootWidth < 760}
        />
      )}
      </div>
      {!bufs.length && loaded && (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 px-4 text-center text-sm text-zinc-500">
          <p>Nessun testo aperto.</p>
          <div className="flex flex-wrap justify-center gap-2">
            <button className="btn" onClick={newText}>
              <Plus className="size-4" /> Nuovo testo (⌘N)
            </button>
            <button className="btn" onClick={() => void openFiles()}>
              <FolderOpen className="size-4" /> Apri… (⌘O)
            </button>
            <button className="btn" onClick={(e) => void trashMenu({ x: e.clientX, y: e.clientY })}>
              Testi chiusi di recente…
            </button>
          </div>
          <p className="text-xs">Puoi anche trascinare qui dei file dal Finder, o usare «Apri con → Skipper».</p>
        </div>
      )}
      {active && (
        <div className="flex items-center gap-3 border-t border-zinc-200 px-3 py-0.5 text-[11px] text-zinc-500 dark:border-zinc-800">
          <EditorShortcuts kind="testi" up />
          <span>
            Riga {cursor.line}, col {cursor.col}
          </span>
          {cursor.sel && <span className="text-sky-700 dark:text-sky-400">{cursor.sel}</span>}
          {csvAt?.col && (
            <span className="text-sky-700 dark:text-sky-400" title="Colonna del CSV sotto il cursore, con il nome dall'intestazione">
              colonna {csvAt.col}
              {csvAt.name ? ` · ${csvAt.name}` : ""}
            </span>
          )}
          {csvAt && <span title="Separatore del CSV, riconosciuto dalle prime righe">separatore {csvAt.sep}</span>}
          <span title="Fine riga del file: si mantiene al salvataggio">{active.crlf ? "CRLF" : "LF"}</span>
          <span className="min-w-0 flex-1 truncate select-text" title={active.path ?? undefined}>
            {active.path ?? "non salvato"}
          </span>
          <select
            className="bg-transparent text-[11px]"
            value={active.lang}
            onChange={(e) => {
              update(active.id, { lang: e.target.value });
              if (active.path) rememberType(active.name, e.target.value);
            }}
            title="Linguaggio (colori, Formatta, controlli)"
          >
            {FILE_TYPES.map((t) => (
              <option key={t.id} value={t.id}>
                {t.label}
              </option>
            ))}
          </select>
          {fileType(active.lang).table && (
            <span className="flex overflow-hidden rounded border border-zinc-300 dark:border-zinc-700" data-csv-view>
              {(["edit", "split", "table"] as const).map((m) => (
                <button
                  key={m}
                  className={`px-1.5 ${(active.view ?? "edit") === m ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
                  onClick={() => update(active.id, { view: m === "edit" ? undefined : m })}
                >
                  {m === "edit" ? "Testo" : m === "split" ? "Affiancato" : "Tabella"}
                </button>
              ))}
            </span>
          )}
          <button className="hover:underline" onClick={() => navigate({ type: "terminal", connId: FS, cwd: active.path ? dirName(active.path) : undefined })} title="Terminale del Mac nella cartella del file">
            <SquareTerminal className="inline size-3" />
          </button>
        </div>
      )}
      {quick && (
        <div className="fixed inset-0 z-40 flex items-start justify-center bg-black/30 pt-24" onClick={() => setQuick(null)}>
          <div className="w-[36rem] max-w-[90vw] rounded-lg border border-zinc-200 bg-white shadow-xl dark:border-zinc-700 dark:bg-zinc-900" onClick={(e) => e.stopPropagation()}>
            <input
              autoFocus
              className="field rounded-b-none border-0 border-b px-3 py-2 text-sm"
              placeholder="Apri: schede, file recenti, file della stessa cartella"
              value={quick.q}
              onChange={(e) => setQuick({ ...quick, q: e.target.value, i: 0 })}
              onKeyDown={(e) => {
                if (e.key === "Escape") setQuick(null);
                else if (e.key === "ArrowDown") (e.preventDefault(), setQuick({ ...quick, i: Math.min(quickItems.length - 1, quick.i + 1) }));
                else if (e.key === "ArrowUp") (e.preventDefault(), setQuick({ ...quick, i: Math.max(0, quick.i - 1) }));
                else if (e.key === "Enter" && quickItems[quick.i]) (quickItems[quick.i].run(), setQuick(null));
              }}
            />
            <div className="max-h-80 overflow-auto p-1 text-sm">
              {quickItems.map((it, i) => (
                <button key={it.key} className={`flex w-full items-baseline gap-2 rounded px-2 py-1 text-left ${i === quick.i ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => (it.run(), setQuick(null))}>
                  <span className="shrink-0">{it.label}</span>
                  <span className={`truncate text-xs ${i === quick.i ? "opacity-80" : "text-zinc-500"}`}>{it.hint}</span>
                </button>
              ))}
              {!quickItems.length && <p className="px-2 py-1 text-zinc-500">Niente da aprire con «{quick.q}».</p>}
            </div>
          </div>
        </div>
      )}
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
    </div>
  );
}
