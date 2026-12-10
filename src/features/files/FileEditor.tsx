/**
 * Bottom panel of the file browser: preview / edit a remote file with the mode suited to its
 * type (see fileTypes.ts): highlighting, «Formatta» (Prettier), syntax checks (JSON, YAML,
 * .env, and `php -l` on the server), logs opened from the end, images and Markdown preview;
 * comparison with the original / the server / the local history / another file (git style,
 * undo of single changes), conflict check before saving, zoom and full screen.
 */
import { lintGutter, linter, setDiagnostics, type Diagnostic } from "@codemirror/lint";
import { Prec, type Extension } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import CodeMirror, { type BasicSetupOptions, type ReactCodeMirrorRef } from "@uiw/react-codemirror";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  AlignLeft,
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  FileCode2,
  GitCompare,
  History,
  Loader2,
  Maximize2,
  Minimize2,
  RefreshCw,
  Save,
  WrapText,
  X,
  Wand2,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { connLabel, api, formatWhen, toAppError, type ConnectionConfig } from "../../lib/api";
import { notify } from "../../lib/notify";
import { isFiles } from "../../lib/capabilities";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { fmtSize } from "../../lib/jobs";
import { useTheme } from "../../lib/theme";
import { Markdown } from "../help/Markdown";
import { useScrollSync } from "../../lib/scrollSync";
import { checkText, lineOf, type Problem } from "./checks";
import { SideBySide, chunkCount, compareTheme, envKeySummary, nextChunk, prevChunk, unifiedCompare, type CompareTarget, type SideBySideApi } from "./Compare";
import { FILE_TYPES, extOf, fileType, isImage, preferredType, rememberType } from "./fileTypes";
import { CsvTable } from "./CsvTable";
import { csvFieldAt, detectSeparator, sepName } from "./csv";
import { usePaneSize } from "../../lib/colwidths";
import { detectIndent, formatText, type FormatError } from "./format";
import { applyTool, selectionInfo, sublimeKeymap, TOOL_MENU, TOOLS } from "./textTools";
import { fileIndent } from "../../lib/pasteIndent";
import { ownsKeys, useActiveSide } from "../../lib/active";
import { baseName, fsApi, joinPath, parentPath, sshFsId, type FsEntry, type TextFile } from "./fsApi";

/** Larger files are shown in part (start or end) and read-only. */
const MAX_BYTES = 2 * 1024 * 1024;

/** Zoom steps of the file list and of the editor. */
export const ZOOMS = [0.85, 1, 1.15, 1.3, 1.5, 1.75];
export const zoomStep = (z: number, dir: 1 | -1 | 0): number => {
  if (dir === 0) return 1;
  const i = ZOOMS.findIndex((x) => x >= z - 0.001);
  const j = Math.max(0, Math.min(ZOOMS.length - 1, (i < 0 ? 1 : i) + dir));
  return ZOOMS[j];
};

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

const toDiag = (p: Problem, len: number): Diagnostic => ({ from: Math.min(p.from, len), to: Math.min(Math.max(p.to, p.from), len), severity: p.severity, message: p.message, source: "Skipper" });
const lf = (t: string) => (t.includes("\r\n") ? t.replace(/\r\n/g, "\n") : t);

function FullButton({ full, onToggle }: { full: boolean; onToggle: () => void }) {
  return (
    <button className="rounded p-0.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={onToggle} title={full ? "Riduci (Esc)" : "Schermo intero (⌃⌘F)"}>
      {full ? <Minimize2 className="size-4" /> : <Maximize2 className="size-4" />}
    </button>
  );
}

export function FileEditor({
  fsId,
  entry,
  protocol,
  conn,
  compareWith,
  onClose,
  onSaved,
  onDirty,
  goto,
}: {
  fsId: string;
  entry: FsEntry;
  protocol: "sftp" | "s3" | "local" | undefined;
  conn: ConnectionConfig;
  /** Open directly compared with this other file (two files selected in the browser). */
  compareWith?: { fsId: string; path: string };
  /** Cursor on this line once loaded (`n`: a new request for the same line). */
  goto?: { line: number; n: number };
  onClose: () => void;
  onSaved: () => void;
  /** Unsaved changes or not (the terminal asks before opening another file over them). */
  onDirty?: (dirty: boolean) => void;
}) {
  const [asText, setAsText] = useState(false);
  const [h, setH] = useState(() => Number(load("files:editorHeight", "320")) || 320);
  const [full, setFull] = useState(false);
  const toggleFull = useCallback(() => setFull((f) => !f), []);
  const rootRef = useRef<HTMLDivElement>(null);
  const activeSide = useActiveSide();
  const sideRef = useRef(activeSide);
  sideRef.current = activeSide;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Only the editor on screen, on the side being worked on (not every open editor).
      if (e.ctrlKey && e.metaKey && e.key.toLowerCase() === "f" && ownsKeys(rootRef.current, sideRef.current)) {
        e.preventDefault();
        toggleFull();
      } else if (e.key === "Escape" && full && !e.defaultPrevented) {
        const t = e.target as HTMLElement | null;
        // Esc first closes menus, dialogs and the editor's search panel.
        if (t?.closest("form, input, textarea, select, .cm-panels, [role=menu]") || document.querySelector("[role=menu]")) return;
        setFull(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [full, toggleFull]);

  return (
    <div
      ref={rootRef}
      className={full ? "fixed inset-0 z-40 flex flex-col bg-white dark:bg-zinc-950" : "flex shrink-0 flex-col border-t border-zinc-300 dark:border-zinc-700"}
      style={full ? undefined : { height: h }}
    >
      {!full && (
        <div
          className="h-1 shrink-0 cursor-row-resize hover:bg-sky-500/60 active:bg-sky-500"
          title="Trascina per ridimensionare"
          onPointerDown={(e) => {
            e.preventDefault();
            const el = e.currentTarget;
            el.setPointerCapture(e.pointerId);
            const y0 = e.clientY;
            const h0 = h;
            let last = h0;
            const move = (ev: PointerEvent) => setH((last = Math.max(140, Math.min(window.innerHeight - 200, h0 - (ev.clientY - y0)))));
            const up = () => {
              el.removeEventListener("pointermove", move);
              el.removeEventListener("pointerup", up);
              store("files:editorHeight", String(last));
            };
            el.addEventListener("pointermove", move);
            el.addEventListener("pointerup", up);
          }}
        />
      )}
      {isImage(entry.name) && !asText ? (
        <ImagePreview
          fsId={fsId}
          entry={entry}
          onClose={onClose}
          full={full}
          onToggleFull={toggleFull}
          onText={extOf(entry.name) === "svg" ? () => setAsText(true) : undefined}
        />
      ) : (
        <TextEditor
          key={entry.path}
          fsId={fsId}
          entry={entry}
          protocol={protocol}
          conn={conn}
          compareWith={compareWith}
          full={full}
          onToggleFull={toggleFull}
          onClose={onClose}
          onSaved={onSaved}
          onDirty={onDirty}
          goto={goto}
        />
      )}
    </div>
  );
}

// ---------- images ----------

const MIME: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  svg: "image/svg+xml",
  ico: "image/x-icon",
  bmp: "image/bmp",
  avif: "image/avif",
};

function ImagePreview({
  fsId,
  entry,
  onClose,
  onText,
  full,
  onToggleFull,
}: {
  fsId: string;
  entry: FsEntry;
  onClose: () => void;
  onText?: () => void;
  full: boolean;
  onToggleFull: () => void;
}) {
  const [url, setUrl] = useState<string | null>(null);
  const [dims, setDims] = useState("");
  const [small, setSmall] = useState(0);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    fsApi
      .readBytes(fsId, entry.path)
      .then((b64) => setUrl(`data:${MIME[extOf(entry.name)] ?? "application/octet-stream"};base64,${b64}`))
      .catch((e) => setError(toAppError(e).message));
  }, [fsId, entry.path, entry.name]);
  return (
    <>
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1 text-xs dark:border-zinc-800">
        <span className="min-w-0 truncate font-mono font-medium" title={entry.path}>
          {entry.path}
        </span>
        <span className="shrink-0 text-zinc-500">
          {fmtSize(entry.size)}
          {dims && ` · ${dims}`}
        </span>
        <span className="flex-1" />
        {onText && (
          <button className="btn px-2 py-0.5 text-xs" onClick={onText} title="Apri l'SVG come testo (XML)">
            <FileCode2 className="size-3.5" /> Come testo
          </button>
        )}
        <FullButton full={full} onToggle={onToggleFull} />
        <button className="rounded p-0.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={onClose} title="Chiudi">
          <X className="size-4" />
        </button>
      </div>
      {error && <p className="bg-red-50 px-3 py-1.5 text-xs text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      <div
        className="flex min-h-0 flex-1 items-center justify-center overflow-auto p-3"
        style={{ backgroundImage: "repeating-conic-gradient(#8882 0% 25%, transparent 0% 50%)", backgroundSize: "16px 16px" }}
      >
        {!url && !error && <Loader2 className="size-5 animate-spin text-zinc-400" />}
        {url && (
          <img
            src={url}
            alt={entry.name}
            className="max-h-full max-w-full object-contain"
            style={small ? { width: small, imageRendering: "pixelated" } : undefined}
            onLoad={(e) => {
              const { naturalWidth: w, naturalHeight: hh } = e.currentTarget;
              setDims(`${w}×${hh} px`);
              // Icons (16–48 px) are enlarged so they can be seen.
              if (w && w <= 64 && hh <= 64) setSmall(w * 4);
            }}
          />
        )}
      </div>
    </>
  );
}

// ---------- text ----------

function TextEditor({
  fsId,
  entry,
  protocol,
  conn,
  compareWith,
  full,
  onToggleFull,
  onClose,
  onSaved,
  onDirty,
  goto: gotoLine,
}: {
  fsId: string;
  entry: FsEntry;
  protocol: "sftp" | "s3" | "local" | undefined;
  conn: ConnectionConfig;
  compareWith?: { fsId: string; path: string };
  goto?: { line: number; n: number };
  full: boolean;
  onToggleFull: () => void;
  onClose: () => void;
  onSaved: () => void;
  onDirty?: (dirty: boolean) => void;
}) {
  const path = entry.path;
  const { resolved } = useTheme();
  const cm = useRef<ReactCodeMirrorRef>(null);
  const side = useRef<SideBySideApi>(null);
  const [initialTail] = useState(() => !!fileType(preferredType(entry.name, "")).tail || entry.size > MAX_BYTES);
  const [tail, setTail] = useState(initialTail);
  const [file, setFile] = useState<TextFile | null>(null);
  // «Apri nell'editor alla riga» (Git panel) and «Nuovo file» (line 1): once the text is in the editor.
  const gone = useRef<number | null>(null);
  useEffect(() => {
    const goto = gotoLine;
    if (!goto || !file || gone.current === goto.n) return;
    let tries = 0;
    const jump = () => {
      const v = cm.current?.view;
      // An empty doc: the text is not in the editor yet (unless the file is empty: a new file).
      if (!v || (v.state.doc.length === 0 && file.text.length > 0)) return void (tries++ < 20 && setTimeout(jump, 50));
      gone.current = goto.n;
      const line = v.state.doc.line(Math.max(1, Math.min(goto.line, v.state.doc.lines)));
      v.dispatch({ selection: { anchor: line.from }, effects: EditorView.scrollIntoView(line.from, { y: "center" }) });
      v.focus();
    };
    jump();
  }, [gotoLine, file]);
  /** Server state when read / last saved: to detect changes made by others. */
  const stamp = useRef<{ modified: number | null; size: number } | null>(null);
  const [draft, setDraft] = useState("");
  const [typeId, setTypeId] = useState("text");
  const [lang, setLang] = useState<Extension>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<"save" | "format" | "php" | "load" | "compare" | null>("load");
  const [wrap, setWrap] = useState(() => load("files:wrap", "1") === "1");
  const [numbers, setNumbers] = useState(() => load("files:lineNumbers", "1") === "1");
  const [zoom, setZoom] = useState(() => Number(load("files:editorZoom", "1")) || 1);
  const [mdView, setMdView] = useState<"edit" | "split" | "preview">(() => {
    const v = load("files:mdView", "split");
    return v === "edit" || v === "preview" ? v : "split";
  });
  const [csvView, setCsvView] = useState<"edit" | "split" | "table">(() => {
    const v = load("files:csvView", "edit");
    return v === "split" || v === "table" ? v : "edit";
  });
  const { size: tableW, handle: tableHandle } = usePaneSize("files:csvTable", { axis: "x", edge: "start", def: 520, min: 240, max: 1600 });
  const [cursor, setCursor] = useState({ line: 1, col: 1, pos: 0 });
  const [selInfo, setSelInfo] = useState<string | null>(null);
  const [cmp, setCmp] = useState<CompareTarget | null>(null);
  const [cmpView, setCmpView] = useState<"unified" | "split">(() => (load("files:cmpView", "unified") === "split" ? "split" : "unified"));
  const [collapse, setCollapse] = useState(() => load("files:cmpCollapse", "0") === "1");
  const [chunks, setChunks] = useState(0);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const type = fileType(typeId);

  const read = useCallback(
    async (fromEnd: boolean) => {
      setBusy("load");
      try {
        const f = await fsApi.readText(fsId, path, MAX_BYTES, fromEnd);
        let text = f.text;
        // Read from the middle of the file: the first line is probably cut.
        if (f.offset > 0) text = text.slice(text.indexOf("\n") + 1);
        setFile({ ...f, text });
        stamp.current = { modified: f.modified, size: f.size };
        setDraft(lf(text));
        setTypeId((cur) => (cur === "text" ? preferredType(entry.name, text.slice(0, 200).split("\n")[0]) : cur));
        setError(null);
        if (fromEnd)
          setTimeout(() => {
            const v = cm.current?.view;
            if (v) v.dispatch({ selection: { anchor: v.state.doc.length }, scrollIntoView: true });
          }, 50);
      } catch (e) {
        setError(toAppError(e).message);
      } finally {
        setBusy(null);
      }
    },
    [fsId, path, entry.name],
  );
  useEffect(() => {
    read(initialTail);
  }, [read, initialTail]);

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

  const editable = !!file && !file.binary && !file.truncated;
  // CodeMirror works with "\n": Windows line endings are put back when saving.
  const crlf = !!file?.text.includes("\r\n");
  const base = file ? lf(file.text) : "";
  const dirty = !!file && draft !== base;
  useEffect(() => {
    onDirty?.(dirty);
  }, [dirty]); // eslint-disable-line react-hooks/exhaustive-deps
  const indent = useMemo(() => detectIndent(base), [base]);
  const canPhp = type.lint === "php" && (protocol === "sftp" || protocol === "local");
  // The «original» comparison follows the file as last read or saved.
  const cmpText = cmp ? (cmp.kind === "original" ? base : cmp.text) : "";

  const goto = (line: number, col = 1) => {
    const v = cm.current?.view;
    if (!v) return;
    const l = v.state.doc.line(Math.max(1, Math.min(line, v.state.doc.lines)));
    v.dispatch({ selection: { anchor: Math.min(l.to, l.from + Math.max(0, col - 1)) }, scrollIntoView: true });
    v.focus();
  };

  /** Replaces the whole buffer through the editor (⌘Z undoes it). */
  const replaceAll = (text: string) => {
    if (cmp && cmpView === "split") return side.current?.setText(text);
    const v = cm.current?.view;
    if (v) v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: text } });
    else setDraft(text);
  };

  /** `php -l` on the server, marking the error line: true/false, null if php is missing. `quiet` (on save): no message, the save says it. */
  const phpCheck = async (text: string, quiet = false): Promise<{ ok: boolean | null; message: string }> => {
    const r = await fsApi.phpLint(fsId, text);
    if (r.unavailable) {
      if (!quiet) notify(r.message, "warn", { key: "php-lint" });
      return { ok: null, message: r.message };
    }
    const v = cm.current?.view;
    if (v) {
      const diags: Diagnostic[] = [];
      if (!r.ok && r.line) {
        const l = v.state.doc.line(Math.min(r.line, v.state.doc.lines));
        diags.push({ from: l.from, to: l.to, severity: "error", message: r.message, source: "php -l" });
      }
      v.dispatch(setDiagnostics(v.state, diags));
    }
    if (!quiet) notify(r.ok ? "PHP: nessun errore di sintassi" : `PHP: ${r.message}`, r.ok ? "ok" : "err", { key: "php-lint" });
    if (!r.ok && r.line) goto(r.line);
    return { ok: r.ok, message: r.message };
  };

  const runPhp = async () => {
    setBusy("php");
    try {
      await phpCheck(draft);
    } catch (e) {
      notify(toAppError(e).message, "err");
    } finally {
      setBusy(null);
    }
  };

  const format = async () => {
    if (!type.format || !editable || busy) return;
    setBusy("format");
    try {
      const out = await formatText(draft, type.format, indent);
      if (out !== draft) replaceAll(out);
      notify(out === draft ? "Già formattato" : `Formattato come ${type.label}: ⌘Z per annullare`);
    } catch (e) {
      const fe = e as FormatError;
      notify(`Non formattabile: ${fe.message ?? String(e)}`, "err");
      if (fe.line) goto(fe.line, fe.column ?? 1);
    } finally {
      setBusy(null);
    }
  };

  const openCompare = (t: CompareTarget) => {
    setCmp(t);
  };

  const save = async () => {
    if (!editable || !dirty || busy || !file) return;
    setBusy("save");
    try {
      // Changed on the server since it was opened (or last saved)?
      const st = stamp.current ? await fsApi.stat(fsId, path).catch(() => null) : null;
      if (st && stamp.current && (st.size !== stamp.current.size || (st.modified ?? null) !== stamp.current.modified)) {
        const v = await formDialog({
          title: "Il file è cambiato sul server",
          body: `${path} è stato modificato dopo che l'hai aperto${st.modified ? ` (alle ${new Date(st.modified * 1000).toLocaleTimeString("it-IT")})` : ""}, forse da un collega o da un deploy. Salvando ora sovrascriveresti quelle modifiche.`,
          fields: [
            {
              name: "c",
              label: "Cosa fare",
              options: [
                { value: "compare", label: "Confronta con la versione del server (consigliato)" },
                { value: "overwrite", label: "Sovrascrivi la versione del server" },
              ],
            },
          ],
          confirmLabel: "Continua",
          danger: true,
        });
        if (!v) return;
        if (v.c === "compare") {
          const f = await fsApi.readText(fsId, path, MAX_BYTES, false);
          if (f.truncated || f.binary) throw new Error("la nuova versione del server non si può confrontare (troppo grande o binaria)");
          // The server's version becomes the starting point; the buffer keeps your edits.
          setFile(f);
          stamp.current = { modified: f.modified, size: f.size };
          openCompare({ kind: "server", label: "Server adesso", text: lf(f.text) });
          notify("Il file era cambiato sul server: rivedi le differenze (puoi annullare le singole modifiche), poi salva", "warn");
          return;
        }
      }
      const problems = (await checkText(type.lint, draft)).filter((p) => p.severity === "error");
      if (problems.length) {
        const first = problems[0];
        const ok = await confirmDialog({
          title: `${type.label}: ${problems.length === 1 ? "c'è un errore" : `ci sono ${problems.length} errori`}`,
          body: `Riga ${lineOf(draft, first.from)}: ${first.message}${problems.length > 1 ? `\n…e altri ${problems.length - 1}` : ""}\n\nSalvare comunque?`,
          confirmLabel: "Salva comunque",
          danger: true,
        });
        if (!ok) return goto(lineOf(draft, first.from));
      }
      if (canPhp) {
        const r = await phpCheck(draft, true).catch(() => ({ ok: null, message: "" }));
        if (
          r.ok === false &&
          !(await confirmDialog({
            title: "Errore di sintassi PHP",
            body: `${r.message}\n\nCon questo errore la pagina (o l'intero sito) potrebbe smettere di funzionare. Salvare comunque?`,
            confirmLabel: "Salva comunque",
            danger: true,
          }))
        )
          return;
      }
      if (conn.production && !(await confirmProd({ action: `Salvare ${path}`, target: conn.name, button: "Salva" }))) return;
      const out = crlf ? draft.replace(/\n/g, "\r\n") : draft;
      // The version being overwritten goes to the local history first.
      await fsApi.writeText(fsId, path, out, file.text);
      setFile({ ...file, text: out, size: new TextEncoder().encode(out).length });
      const after = await fsApi.stat(fsId, path).catch(() => null);
      stamp.current = after ? { modified: after.modified, size: after.size } : null;
      setError(null);
      if (cmp?.kind === "server") setCmp(null);
      notify(`Salvato ${entry.name} (la versione precedente è nella Cronologia)`);
      onSaved();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(null);
    }
  };

  const askGoto = async () => {
    const v = await formDialog({ title: "Vai alla riga", fields: [{ name: "l", label: "Riga (o riga:colonna)", value: String(cursor.line) }], confirmLabel: "Vai" });
    const m = v && /^(\d+)(?::(\d+))?$/.exec(v.l.trim());
    if (m) goto(Number(m[1]), m[2] ? Number(m[2]) : 1);
  };

  const setZoomStep = (dir: 1 | -1 | 0) =>
    setZoom((z) => {
      const n = zoomStep(z, dir);
      store("files:editorZoom", String(n));
      return n;
    });

  // ---------- comparison sources ----------

  /** Reads another file as comparison text (same server or another connection). */
  const compareFile = async (otherFs: string, otherPath: string, label: string) => {
    setBusy("compare");
    try {
      const f = await fsApi.readText(otherFs, otherPath, MAX_BYTES, false);
      if (f.truncated || f.binary) throw new Error(`${otherPath}: troppo grande o binario per un confronto`);
      const text = lf(f.text);
      openCompare({ kind: "other", label, text, summary: type.lint === "env" ? envKeySummary(draft, text, baseName(otherPath)) : undefined });
    } catch (e) {
      notify(toAppError(e).message, "err");
    } finally {
      setBusy(null);
    }
  };

  useEffect(() => {
    if (compareWith && file && !cmp) compareFile(compareWith.fsId, compareWith.path, baseName(compareWith.path));
    // Only once the file is loaded.
  }, [file !== null]); // eslint-disable-line react-hooks/exhaustive-deps

  const historyMenu = async (e: React.MouseEvent) => {
    const at = { x: e.clientX, y: e.clientY };
    try {
      const versions = await fsApi.historyList(fsId, path);
      const items: MenuItem[] = [{ header: "Versioni sovrascritte da Skipper (solo su questo Mac)" }];
      if (!versions.length) items.push({ label: "Nessuna versione: se ne crea una a ogni salvataggio", disabled: true });
      for (const v of versions)
        items.push({
          key: String(v.id),
          label: `${formatWhen(v.savedAt)} · ${fmtSize(v.size)}`,
          onClick: async () => {
            try {
              const text = lf(await fsApi.historyRead(v.id));
              openCompare({ kind: "history", label: `Versione del ${formatWhen(v.savedAt)}`, text });
            } catch (err) {
              notify(toAppError(err).message, "err");
            }
          },
        });
      if (versions.length)
        items.push("sep", {
          label: "Svuota la cronologia di questo file…",
          onClick: async () => {
            if (await confirmDialog({ title: "Svuotare la cronologia?", body: `Le ${versions.length} versioni salvate di ${entry.name} vengono eliminate da questo Mac.`, confirmLabel: "Svuota", danger: true })) {
              await fsApi.historyClear(fsId, path);
              notify("Cronologia svuotata");
            }
          },
        });
      setMenu({ ...at, items });
    } catch (err) {
      notify(toAppError(err).message, "err");
    }
  };

  const compareMenu = async (e: React.MouseEvent) => {
    const at = { x: e.clientX, y: e.clientY };
    const items: MenuItem[] = [{ label: "Originale (com'era all'apertura)", disabled: !dirty, onClick: () => openCompare({ kind: "original", label: "Originale", text: "" }) }];
    if (type.lint === "env") {
      const dir = parentPath(path);
      for (const name of [".env.example", ".env"].filter((n) => n !== entry.name)) {
        const other = joinPath(dir, name);
        const exists = await fsApi.stat(fsId, other).catch(() => null);
        if (exists) items.push({ label: `${name} (stessa cartella)`, hint: "anche le variabili mancanti", onClick: () => compareFile(fsId, other, name) });
      }
    }
    items.push({
      label: "Altro file o altra connessione…",
      onClick: async () => {
        const conns = await api.listConnections().catch(() => [] as ConnectionConfig[]);
        const options = [
          { value: fsId, label: "Questa connessione" },
          ...conns
            .flatMap((c) => (isFiles(c.kind) ? [{ value: c.id, c }] : c.ssh ? [{ value: sshFsId(c.id), c }] : []))
            .filter((o) => o.value !== fsId)
            .sort((a, b) => a.c.group.localeCompare(b.c.group) || a.c.name.localeCompare(b.c.name))
            .map((o) => ({ value: o.value, label: `${connLabel(o.c)}${o.c.production ? " (PROD)" : ""}` })),
        ];
        const v = await formDialog({
          title: "Confronta con…",
          body: "Lo stesso file su un altro server (staging/produzione) o un altro file. Si salva sempre il file aperto.",
          fields: [
            { name: "fs", label: "Connessione", options },
            { name: "path", label: "Percorso", value: path },
          ],
          confirmLabel: "Confronta",
        });
        if (!v?.path.trim()) return;
        const label = v.fs === fsId ? v.path.trim() : `${options.find((o) => o.value === v.fs)?.label}: ${v.path.trim()}`;
        compareFile(v.fs, v.path.trim(), label);
      },
    });
    setMenu({ ...at, items });
  };

  // The keymap is built once per type: it calls the latest handlers through refs.
  const actions = useRef({ save, format, askGoto, setZoomStep });
  actions.current = { save, format, askGoto, setZoomStep };

  const close = async () => {
    if (dirty && !(await confirmDialog({ title: "Modifiche non salvate", body: `Chiudere ${entry.name} perdendo le modifiche?`, confirmLabel: "Chiudi senza salvare", danger: true }))) return;
    onClose();
  };

  /** Language, wrapping, zoom, keys and checks: shared by the editor and the side-by-side view. */
  const common = useMemo(() => {
    const kind = type.lint;
    const out: Extension[] = [
      lang,
      EditorView.theme({ "&": { fontSize: `${Math.round(12 * zoom)}px` } }),
      Prec.highest(
        keymap.of([
          { key: "Mod-s", preventDefault: true, run: () => (actions.current.save(), true) },
          { key: "Shift-Alt-f", preventDefault: true, run: () => (actions.current.format(), true) },
          { key: "Ctrl-g", preventDefault: true, run: () => (actions.current.askGoto(), true) },
          { key: "Mod-=", preventDefault: true, run: () => (actions.current.setZoomStep(1), true) },
          { key: "Mod-+", preventDefault: true, run: () => (actions.current.setZoomStep(1), true) },
          { key: "Mod--", preventDefault: true, run: () => (actions.current.setZoomStep(-1), true) },
          { key: "Mod-0", preventDefault: true, run: () => (actions.current.setZoomStep(0), true) },
        ]),
      ),
      lintGutter(),
      sublimeKeymap,
      fileIndent(indent),
    ];
    if (wrap) out.push(EditorView.lineWrapping);
    if (kind && kind !== "php") out.push(linter(async (v) => (await checkText(kind, v.state.doc.toString())).map((p) => toDiag(p, v.state.doc.length)), { delay: 400 }));
    return out;
  }, [lang, type, wrap, zoom, indent]);

  const unified = !!cmp && cmpView === "unified";
  const extensions = useMemo(() => {
    const out: Extension[] = [
      common,
      EditorView.updateListener.of((u) => {
        if (u.selectionSet || u.docChanged) {
          const head = u.state.selection.main.head;
          const l = u.state.doc.lineAt(head);
          setCursor({ line: l.number, col: head - l.from + 1, pos: head });
          setSelInfo(selectionInfo(u.state));
        }
        if (u.docChanged || u.startState.doc.length === 0) setChunks(chunkCount(u.state));
      }),
    ];
    if (unified) out.push(unifiedCompare(cmpText, collapse), compareTheme);
    return out;
  }, [common, unified, cmpText, collapse]);

  const basicSetup = useMemo<BasicSetupOptions>(
    () => ({ autocompletion: false, highlightActiveLine: editable, lineNumbers: numbers, foldGutter: numbers, tabSize: indent.width }),
    [editable, numbers, indent.width],
  );

  const changeType = (id: string) => {
    setTypeId(id);
    rememberType(entry.name, id);
  };

  const toggle = (on: boolean, set: (v: boolean) => void, key: string) => () => {
    set(!on);
    store(key, on ? "0" : "1");
  };

  const md = !!type.markdown && mdView !== "edit" && !cmp;
  const tbl = !!type.table && csvView !== "edit" && !cmp;
  const csvAt = useMemo(() => (type.table && draft ? { ...csvFieldAt(draft, cursor.pos), sep: sepName(detectSeparator(draft.slice(0, 64_000))) } : null), [type.table, draft, cursor.pos]);
  const pickCell = (pos: number) => {
    const v = cm.current?.view;
    if (!v || csvView === "table") return;
    v.dispatch({ selection: { anchor: pos }, scrollIntoView: true });
    v.focus();
  };
  // «Affiancato»: the editor and the preview scroll together.
  const [cmView, setCmView] = useState<EditorView | null>(null);
  const [previewEl, setPreviewEl] = useState<HTMLDivElement | null>(null);
  useScrollSync(cmView, previewEl, md && mdView === "split");
  const seg = (on: boolean) => `px-2 py-0.5 ${on ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`;
  const navChunk = (dir: 1 | -1) => {
    if (cmpView === "split") return dir > 0 ? side.current?.next() : side.current?.prev();
    const v = cm.current?.view;
    if (v) (dir > 0 ? nextChunk : prevChunk)(v), v.focus();
  };

  return (
    <>
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 border-b border-zinc-200 px-3 py-1 text-xs dark:border-zinc-800">
        <span className="min-w-0 truncate font-mono font-medium" title={path}>
          {full && <span className="mr-2 font-sans text-zinc-500">{conn.name}</span>}
          {path}
          {dirty ? " •" : ""}
        </span>
        {file && <span className="shrink-0 text-zinc-500">{fmtSize(file.size)}</span>}
        {file?.truncated && (
          <span className="shrink-0 text-amber-600" title="File grande: se ne vede una parte, in sola lettura. Scaricalo per averlo tutto.">
            {tail ? "ultimi" : "primi"} {fmtSize(MAX_BYTES)}, sola lettura
          </span>
        )}
        {file?.binary && <span className="shrink-0 text-amber-600">file binario: sola lettura</span>}
        <span className="flex-1" />
        <select
          className="field w-auto py-0 text-xs"
          value={typeId}
          onChange={(e) => changeType(e.target.value)}
          title="Tipo di file (riconosciuto dal nome o dalla prima riga; una scelta diversa viene ricordata per questa estensione)"
        >
          {FILE_TYPES.map((t) => (
            <option key={t.id} value={t.id}>
              {t.label}
            </option>
          ))}
        </select>
        {file?.truncated && (
          <div className="flex overflow-hidden rounded border border-zinc-300 dark:border-zinc-700" title="Quale parte del file mostrare">
            {[false, true].map((t) => (
              <button key={String(t)} className={seg(tail === t)} onClick={() => (setTail(t), read(t))}>
                {t ? "Fine" : "Inizio"}
              </button>
            ))}
          </div>
        )}
        {(type.tail || file?.truncated) && (
          <button className="btn px-1.5 py-0.5 text-xs" onClick={() => read(tail)} disabled={busy === "load"} title={tail ? "Rileggi la fine del file (righe nuove)" : "Rileggi il file"}>
            <RefreshCw className={`size-3.5 ${busy === "load" ? "animate-spin" : ""}`} />
          </button>
        )}
        {type.markdown && !cmp && (
          <div className="flex overflow-hidden rounded border border-zinc-300 dark:border-zinc-700">
            {(["edit", "split", "preview"] as const).map((m) => (
              <button key={m} className={seg(mdView === m)} onClick={() => (setMdView(m), store("files:mdView", m))}>
                {m === "edit" ? "Modifica" : m === "split" ? "Affiancato" : "Anteprima"}
              </button>
            ))}
          </div>
        )}
        {type.table && !cmp && (
          <div className="flex overflow-hidden rounded border border-zinc-300 dark:border-zinc-700">
            {(["edit", "split", "table"] as const).map((m) => (
              <button key={m} className={seg(csvView === m)} onClick={() => (setCsvView(m), store("files:csvView", m))}>
                {m === "edit" ? "Modifica" : m === "split" ? "Affiancato" : "Tabella"}
              </button>
            ))}
          </div>
        )}
        {editable && (
          <button
            className={`btn px-2 py-0.5 text-xs ${cmp?.kind === "original" ? "ring-1 ring-sky-500" : ""}`}
            disabled={!dirty && cmp?.kind !== "original"}
            onClick={() => (cmp?.kind === "original" ? setCmp(null) : openCompare({ kind: "original", label: "Originale", text: "" }))}
            title="Mostra le modifiche rispetto al file com'era all'apertura, con la possibilità di annullarne una alla volta"
          >
            <GitCompare className="size-3.5" /> Modifiche
          </button>
        )}
        {editable && (
          <button className="btn px-2 py-0.5 text-xs" onClick={compareMenu} disabled={busy === "compare"} title="Confronta con un altro file, la stessa cartella o un'altra connessione">
            {busy === "compare" ? <Loader2 className="size-3.5 animate-spin" /> : <GitCompare className="size-3.5" />} Confronta…
          </button>
        )}
        {editable && (
          <button className="btn px-2 py-0.5 text-xs" onClick={historyMenu} title="Versioni precedenti sovrascritte da Skipper (salvate su questo Mac)">
            <History className="size-3.5" /> Cronologia
          </button>
        )}
        {type.format && editable && (
          <button className="btn px-2 py-0.5 text-xs" onClick={format} disabled={!!busy} title={`Riformatta il codice ${type.label} (⇧⌥F); ⌘Z per annullare. Non salva da solo.`}>
            {busy === "format" ? <Loader2 className="size-3.5 animate-spin" /> : <AlignLeft className="size-3.5" />} Formatta
          </button>
        )}
        {editable && (
          <button
            className="btn px-2 py-0.5 text-xs"
            disabled={!!busy || !!cmp}
            title="Ordina righe, togli duplicati, maiuscole/minuscole, Base64, URL, JSON… sulla selezione (o su tutto il testo)"
            onClick={(e) =>
              setMenu({
                x: e.clientX,
                y: e.clientY,
                items: TOOL_MENU.map((id) =>
                  id === null
                    ? ("sep" as const)
                    : {
                        key: id,
                        label: TOOLS[id].label,
                        onClick: () => {
                          const v = cm.current?.view;
                          if (!v) return;
                          try {
                            applyTool(v, id);
                          } catch (err) {
                            notify(`${TOOLS[id].label}: ${err instanceof Error ? err.message : String(err)}`, "err");
                          }
                        },
                      },
                ),
              })
            }
          >
            <Wand2 className="size-3.5" /> Strumenti
          </button>
        )}
        {canPhp && (
          <button className="btn px-2 py-0.5 text-xs" onClick={runPhp} disabled={!!busy} title="Controlla la sintassi con il PHP del server (php -l); viene fatto anche prima di salvare">
            {busy === "php" ? <Loader2 className="size-3.5 animate-spin" /> : <CheckCircle2 className="size-3.5" />} Verifica PHP
          </button>
        )}
        <button className={`rounded p-1 ${wrap ? "bg-zinc-200 dark:bg-zinc-700" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={toggle(wrap, setWrap, "files:wrap")} title="A capo automatico">
          <WrapText className="size-3.5" />
        </button>
        <button
          className={`rounded px-1 font-mono text-[10px] leading-5 ${numbers ? "bg-zinc-200 dark:bg-zinc-700" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`}
          onClick={toggle(numbers, setNumbers, "files:lineNumbers")}
          title="Numeri di riga"
        >
          123
        </button>
        {editable && (
          <button className="btn btn-primary px-2 py-0.5 text-xs" disabled={!dirty || !!busy} onClick={save} title="Salva sul server (⌘S)">
            {busy === "save" ? <Loader2 className="size-3.5 animate-spin" /> : <Save className="size-3.5" />} Salva
          </button>
        )}
        <FullButton full={full} onToggle={onToggleFull} />
        <button className="rounded p-0.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={close} title="Chiudi">
          <X className="size-4" />
        </button>
      </div>
      {cmp && (
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 border-b border-sky-200 bg-sky-50 px-3 py-1 text-xs dark:border-sky-900 dark:bg-sky-950/40">
          <GitCompare className="size-3.5 shrink-0 text-sky-600" />
          <span className="min-w-0 truncate">
            Confronto con <b>{cmp.label}</b>
            {cmpView === "split" ? " (a sinistra)" : ""}:{" "}
            {chunks === 0 ? "nessuna differenza" : chunks === 1 ? "1 blocco diverso" : `${chunks} blocchi diversi`}
          </span>
          <button className="rounded p-0.5 hover:bg-sky-100 dark:hover:bg-sky-900" disabled={!chunks} onClick={() => navChunk(-1)} title="Differenza precedente">
            <ArrowUp className="size-3.5" />
          </button>
          <button className="rounded p-0.5 hover:bg-sky-100 dark:hover:bg-sky-900" disabled={!chunks} onClick={() => navChunk(1)} title="Differenza successiva">
            <ArrowDown className="size-3.5" />
          </button>
          <span className="flex-1" />
          <label className="flex cursor-pointer items-center gap-1" title="Nasconde le righe uguali lontane dalle differenze">
            <input type="checkbox" checked={collapse} onChange={() => (setCollapse(!collapse), store("files:cmpCollapse", collapse ? "0" : "1"))} /> Solo le parti cambiate
          </label>
          <div className="flex overflow-hidden rounded border border-zinc-300 dark:border-zinc-700">
            {(["unified", "split"] as const).map((m) => (
              <button key={m} className={seg(cmpView === m)} onClick={() => (setCmpView(m), store("files:cmpView", m))}>
                {m === "unified" ? "Unica" : "Affiancata"}
              </button>
            ))}
          </div>
          {editable && (
            <button
              className="btn px-2 py-0.5 text-xs"
              disabled={!chunks}
              onClick={async () => {
                if (await confirmDialog({ title: "Annullare tutte le differenze?", body: `Il testo diventa uguale a «${cmp.label}» (⌘Z per tornare indietro, nulla viene salvato finché non premi Salva).`, confirmLabel: "Annulla tutte" }))
                  replaceAll(cmpText);
              }}
              title="Rende il testo uguale a quello di confronto"
            >
              Annulla tutte
            </button>
          )}
          <button className="rounded p-0.5 hover:bg-sky-100 dark:hover:bg-sky-900" onClick={() => setCmp(null)} title="Chiudi il confronto">
            <X className="size-3.5" />
          </button>
          {cmp.summary && <div className="w-full text-[11px] text-sky-800 select-text dark:text-sky-300">{cmp.summary}</div>}
        </div>
      )}
      {error && <p className="bg-red-50 px-3 py-1.5 text-xs text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      {!file && !error && (
        <div className="flex flex-1 items-center justify-center text-zinc-400">
          <Loader2 className="size-5 animate-spin" />
        </div>
      )}
      {file && (
        <div className="flex min-h-0 flex-1">
          {cmp && cmpView === "split" ? (
            <SideBySide
              ref={side}
              original={cmpText}
              value={draft}
              onChange={setDraft}
              onChunks={setChunks}
              extensions={common}
              theme={resolved}
              basicSetup={basicSetup}
              collapse={collapse}
              editable={editable}
            />
          ) : (
            <CodeMirror
              // A new comparison (or collapse setting) needs a fresh editor state.
              key={cmp ? `${cmp.kind}:${cmp.label}:${collapse}` : "plain"}
              ref={cm}
              value={draft}
              height="100%"
              className={`min-h-0 min-w-0 overflow-hidden text-xs ${(md && mdView === "preview") || (tbl && csvView === "table") ? "hidden" : "flex-1"}`}
              theme={resolved}
              editable={editable}
              readOnly={!editable}
              extensions={extensions}
              onChange={setDraft}
              onCreateEditor={(v) => (setChunks(chunkCount(v.state)), setCmView(v))}
              basicSetup={basicSetup}
            />
          )}
          {md && (
            <div ref={setPreviewEl} className={`min-w-0 flex-1 overflow-y-auto select-text ${mdView === "split" ? "border-l border-zinc-200 dark:border-zinc-800" : ""}`}>
              <article className="mx-auto max-w-3xl px-6 py-4" style={{ fontSize: Math.round(14 * zoom) }}>
                <Markdown source={draft} lineMarks={mdView === "split"} ctx={{ image: (src) => (/^https:\/\//.test(src) ? src : undefined), link: (href) => void (/^https?:/.test(href) && openUrl(href)) }} />
              </article>
            </div>
          )}
          {tbl && (
            <div className={`relative flex min-w-0 ${csvView === "split" ? "shrink-0 border-l border-zinc-200 dark:border-zinc-800" : "flex-1"}`} style={csvView === "split" ? { width: tableW } : undefined}>
              {csvView === "split" && tableHandle}
              <CsvTable text={draft} onPick={csvView === "split" ? pickCell : undefined} className="min-w-0 flex-1" />
            </div>
          )}
        </div>
      )}
      {file && (
        <div className="flex items-center gap-3 border-t border-zinc-200 px-3 py-0.5 text-[11px] text-zinc-500 dark:border-zinc-800">
          <button className="hover:underline" onClick={askGoto} title="Vai alla riga (⌃G)">
            Riga {cursor.line}, col {cursor.col}
          </button>
          {selInfo && <span className="text-sky-700 dark:text-sky-400">{selInfo}</span>}
          {csvAt?.col && (
            <span className="text-sky-700 dark:text-sky-400" title="Colonna del CSV sotto il cursore, con il nome dall'intestazione">
              colonna {csvAt.col}
              {csvAt.name ? ` · ${csvAt.name}` : ""}
            </span>
          )}
          {csvAt && <span title="Separatore del CSV, riconosciuto dalle prime righe">separatore {csvAt.sep}</span>}
          <span>{crlf ? "CRLF" : "LF"}</span>
          <span>{indent.tabs ? "Tab" : `${indent.width} spazi`}</span>
          <span>{type.label}</span>
          <span className="flex-1" />
          <span className="flex items-center gap-0.5" title="Dimensione del testo (⌘+ / ⌘− / ⌘0 con il cursore nell'editor)">
            <button className="rounded px-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setZoomStep(-1)}>
              −
            </button>
            <button className="w-9 rounded tabular-nums hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setZoomStep(0)}>
              {Math.round(zoom * 100)}%
            </button>
            <button className="rounded px-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setZoomStep(1)}>
              +
            </button>
          </span>
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </>
  );
}
