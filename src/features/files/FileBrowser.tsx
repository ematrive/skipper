/**
 * Remote file browser (single remote pane, like Cyberduck): navigation, sort/filter, context
 * menu, upload from the Finder (drag & drop onto the list or a folder row) or a dialog,
 * download into a chosen folder, text preview/editor in the bottom panel.
 */
import { elementAtDrop } from "../../lib/nativeDrop";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  Download,
  Eye,
  EyeOff,
  File as FileIcon,
  FilePlus,
  Folder,
  FolderPlus,
  FolderUp,
  Home,
  Loader2,
  RefreshCw,
  SquareTerminal,
  Search,
  Upload,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { toAppError, withHostKeyPrompt, type ConnectionConfig } from "../../lib/api";
import { useTableColumns } from "../../lib/colwidths";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { confirmProd, prodNote } from "../../lib/prodConfirm";
import { cancelJob, dismissJob, fmtSize, useJobs, whenJobEnds } from "../../lib/jobs";
import { dragTempDir, isDragOutPath, localJoin, startNativeDrag } from "./dragOut";
import { FileEditor, zoomStep } from "./FileEditor";
import { navigate } from "../../lib/nav";
import { baseName, freeName, fsApi, isArchive, joinPath, macApi, modeString, parentPath, parseMode, type Conflict, type FsEntry, type FsInfo, type OpenWithApp } from "./fsApi";
import { notify, notifyError } from "../../lib/notify";
import { GitBadge } from "../git/GitBadge";
import { GitPanel } from "../git/GitPanel";
import { useGitRepo } from "../git/useGitRepo";
import { usePublishOpen } from "../../lib/openitems";

/** Larger selections are not downloaded for a drag (use «Scarica»). */
const MAX_DRAG_BYTES = 2 * 1024 ** 3;

type SortKey = "name" | "size" | "modified" | "mode" | "owner";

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

const fmtDate = (s: number | null) => (s == null ? "" : new Date(s * 1000).toLocaleString("it-IT", { dateStyle: "short", timeStyle: "short" }));

export function FileBrowser({ fsId, conn, goto, openSection = "files", onShow }: { fsId: string; conn: ConnectionConfig; /** Open this folder (e.g. «Mostra nei File» from the terminal). */ goto?: { path: string; n: number } | null; /** Section of the pane it is in («In corso»): «files», or the S3 / SFTP resource's id. */ openSection?: string; /** Brings the files in front where they are nested (the SFTP resource's «File»). */ onShow?: () => void }) {
  const [info, setInfo] = useState<FsInfo | null>(null);
  const [path, setPath] = useState("");
  const [entries, setEntries] = useState<FsEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [sel, setSel] = useState<Set<string>>(new Set());
  const anchor = useRef<string | null>(null);
  const [sort, setSort] = useState<{ key: SortKey; asc: boolean }>({ key: "name", asc: true });
  const [filter, setFilter] = useState("");
  const [hidden, setHidden] = useState(() => load("files:hidden", "1") === "1");
  const [back, setBack] = useState<string[]>([]);
  const [fwd, setFwd] = useState<string[]>([]);
  const [editingPath, setEditingPath] = useState<string | null>(null);
  const [dropDir, setDropDir] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; entry: FsEntry | null } | null>(null);
  const [editor, setEditor] = useState<FsEntry | null>(null);
  const editorDirty = useRef(false);
  const [editorUnsaved, setEditorUnsaved] = useState(false);
  // «In corso» (Home, ⌘K): the file open in the editor.
  usePublishOpen(
    openSection,
    editor
      ? [{ tab: `file:${editor.path}`, icon: "file", title: editor.name, detail: editor.path.replace(/\/[^/]*$/, "") || "/", status: editorUnsaved ? ("dirty" as const) : undefined, statusText: editorUnsaved ? "Modifiche non salvate" : undefined, focus: onShow }]
      : [],
    editor ? `file:${editor.path}` : null,
  );
  /** `from` was moved or renamed to `to`: the open file (or one inside the folder) follows it. With
   * unsaved changes it stays where it is (reopening would lose them), with a warning. */
  const followMove = (from: string, to: string) => {
    if (!editor || (editor.path !== from && !editor.path.startsWith(`${from}/`))) return;
    const now = to + editor.path.slice(from.length);
    if (editorDirty.current) return notify(`Il file aperto è stato spostato in ${now}: salva o chiudi l'anteprima, le modifiche non salvate sono ancora sul vecchio percorso.`, "warn");
    setEditor({ ...editor, path: now, name: baseName(now) });
    setCompareWith(null);
    setEditorGoto(undefined);
  };
  /** Second file of «Confronta» (two files selected). */
  const [compareWith, setCompareWith] = useState<string | null>(null);
  const [zoom, setZoom] = useState(() => Number(load("files:zoom", "1")) || 1);
  /** ⌘C / ⌘X: items to copy or move with ⌘V into another folder. */
  const [clip, setClip] = useState<{ items: FsEntry[]; copy: boolean } | null>(null);
  const [noteText, setNoteText] = useState<string | null>(null);
  /** A job on the server (copy, size, compress, extract): its note at the bottom, with «annulla». */
  const [busy, setBusy] = useState<{ id: string; label: string } | null>(null);
  const zoomBy = (dir: 1 | -1 | 0) =>
    setZoom((z) => {
      const n = zoomStep(z, dir);
      store("files:zoom", String(n));
      return n;
    });
  const rootRef = useRef<HTMLDivElement>(null);
  const pathRef = useRef(path);
  pathRef.current = path;
  const tc = useTableColumns(["name", "size", "modified", "mode", "owner"], [320, 90, 140, 100, 140], "files");

  const list = useCallback(
    async (p: string) => {
      setLoading(true);
      try {
        const es = await fsApi.list(fsId, p);
        setEntries(es);
        setPath(p);
        setError(null);
        return true;
      } catch (e) {
        setError(toAppError(e).message);
        return false;
      } finally {
        setLoading(false);
      }
    },
    [fsId],
  );

  const go = useCallback(
    async (p: string) => {
      const from = pathRef.current;
      if (p === from) return list(p);
      if (await list(p)) {
        setSel(new Set());
        anchor.current = null;
        if (from) setBack((b) => [...b.slice(-50), from]);
        setFwd([]);
      }
    },
    [list],
  );

  const refresh = useCallback(() => list(pathRef.current), [list]);

  useEffect(() => {
    let alive = true;
    setLoading(true);
    withHostKeyPrompt(() => fsApi.open(fsId))
      .then(async (i) => {
        if (!alive) return;
        setInfo(i);
        await list(i.start);
      })
      .catch((e) => alive && (setError(toAppError(e).message), setLoading(false)));
    return () => {
      alive = false;
    };
  }, [fsId, list]);

  // Folder requested from outside, once the file system is open.
  const lastGoto = useRef(0);
  useEffect(() => {
    if (info && goto && goto.n !== lastGoto.current) {
      lastGoto.current = goto.n;
      void go(goto.path);
    }
  }, [info, goto, go]);

  /** SSH file systems can open a terminal in a folder (S3 cannot). */
  const termConnId = info?.protocol === "sftp" || info?.protocol === "local" ? (fsId.startsWith("ssh:") ? fsId.slice(4) : fsId) : null;
  const terminalHere = (dir: string) => termConnId && navigate({ type: "terminal", connId: termConnId, cwd: dir });
  /** Questo Mac: the Finder's actions in the menu (Apri con, Mostra nel Finder, Duplica…). */
  const isLocal = info?.protocol === "local";
  const [gitOpen, setGitOpen] = useState(() => load("files:git", "0") === "1");
  const git = useGitRepo(termConnId, info && path ? path : null, gitOpen);
  const toggleGit = () => setGitOpen((o) => (store("files:git", o ? "0" : "1"), !o));
  const gitShown = gitOpen && (git.status?.kind === "repo" || git.status?.kind === "foreign");
  const [editorGoto, setEditorGoto] = useState<{ line: number; n: number } | undefined>(undefined);
  const openFromGit = async (p: string, line?: number) => {
    try {
      const entry = await fsApi.stat(fsId, p);
      if (entry && !entry.dir) (setEditor(entry), setEditorGoto(line ? { line, n: Date.now() } : undefined));
      else notify(`${p} non è un file`, "warn");
    } catch (e) {
      notifyError(e);
    }
  };

  const shown = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    const out = entries.filter((e) => (hidden || !e.name.startsWith(".")) && (!needle || e.name.toLowerCase().includes(needle)));
    const dir = sort.asc ? 1 : -1;
    const cmp = (a: FsEntry, b: FsEntry) => {
      switch (sort.key) {
        case "size":
          return a.size - b.size;
        case "modified":
          return (a.modified ?? 0) - (b.modified ?? 0);
        case "mode":
          return (a.mode ?? 0) - (b.mode ?? 0);
        case "owner":
          return (a.owner ?? "").localeCompare(b.owner ?? "");
        default:
          return a.name.localeCompare(b.name, "it", { numeric: true, sensitivity: "base" });
      }
    };
    return out.sort((a, b) => (a.dir !== b.dir ? (a.dir ? -1 : 1) : cmp(a, b) * dir || a.name.localeCompare(b.name)));
  }, [entries, filter, hidden, sort]);

  const selected = shown.filter((e) => sel.has(e.path));

  // ---------- actions ----------

  /** On production, asks before changing anything (not off production). */
  const askProd = async (action: string, detail?: string) => !conn.production || (await confirmProd({ action, target: conn.name, detail, button: "Procedi" }));

  const upload = async (localPaths: string[], dir: string) => {
    if (!localPaths.length) return;
    const names = localPaths.map(baseName);
    let existing: Set<string>;
    try {
      existing = new Set((dir === pathRef.current ? entries : await fsApi.list(fsId, dir)).map((e) => e.name));
    } catch (e) {
      notify(toAppError(e).message, "err");
      return;
    }
    const clash = names.filter((n) => existing.has(n));
    let conflict: Conflict = "overwrite";
    if (clash.length) {
      const v = await formDialog({
        title: clash.length === 1 ? `«${clash[0]}» esiste già` : `${clash.length} elementi esistono già`,
        body: `${clash.slice(0, 8).join(", ")}${clash.length > 8 ? "…" : ""}\nin ${dir}${conn.production ? `\n\n${prodNote(conn.name)}` : ""}`,
        fields: [
          {
            name: "c",
            label: "Cosa fare",
            options: [
              { value: "rename", label: "Mantieni entrambi (il nuovo diventa «nome (2)»)" },
              { value: "overwrite", label: "Sostituisci (le cartelle vengono unite)" },
              { value: "skip", label: "Salta quelli già presenti" },
            ],
          },
        ],
        confirmLabel: "Carica",
        danger: conn.production,
      });
      if (!v) return;
      conflict = v.c as Conflict;
    } else if (!(await askProd(`Caricare ${names.length === 1 ? `«${names[0]}»` : `${names.length} elementi`}`, `In ${dir}.`))) {
      return;
    }
    const title = `↑ ${names.length === 1 ? names[0] : `${names.length} elementi`} → ${info?.server ?? conn.name}:${dir}`;
    const id = await fsApi.upload(fsId, title, localPaths, dir, conflict);
    whenJobEnds(id).then(() => pathRef.current === dir && refresh());
  };

  const pickUpload = async (folders: boolean) => {
    const r = await openDialog({ multiple: true, directory: folders, title: folders ? "Cartelle da caricare" : "File da caricare" });
    if (r) upload(Array.isArray(r) ? r : [r], pathRef.current);
  };

  const download = async (items: FsEntry[]) => {
    if (!items.length) return;
    const dir = await openDialog({ directory: true, defaultPath: load("files:downloadDir", "") || undefined, title: "Scarica in…" });
    if (!dir || Array.isArray(dir)) return;
    store("files:downloadDir", dir);
    const title = `↓ ${items.length === 1 ? items[0].name : `${items.length} elementi`} da ${info?.server ?? conn.name}`;
    // Like a browser: an existing local file is kept and the new one becomes "name (2)".
    await fsApi.download(fsId, title, items.map((e) => e.path), dir, "rename");
  };

  const mkdir = async () => {
    const v = await formDialog({ title: "Nuova cartella", body: `in ${pathRef.current}`, fields: [{ name: "n", label: "Nome" }], confirmLabel: "Crea" });
    const n = v?.n.trim();
    if (!n) return;
    if (!(await askProd(`Creare la cartella «${n}»`, `In ${pathRef.current}.`))) return;
    try {
      await fsApi.mkdir(fsId, joinPath(pathRef.current, n));
      await refresh();
      setSel(new Set([joinPath(pathRef.current, n)]));
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };

  const newFile = async () => {
    const dir = pathRef.current;
    const v = await formDialog({ title: "Nuovo file", body: `in ${dir}`, fields: [{ name: "n", label: "Nome (con estensione, es. note.md, .env.local)" }], confirmLabel: "Crea" });
    const n = v?.n.trim();
    if (!n) return;
    if (n.includes("/")) return notify("Il nome non può contenere «/»", "err");
    const path = joinPath(dir, n);
    try {
      if (await fsApi.stat(fsId, path)) return notify(`Esiste già: ${path}`, "err");
      if (!(await askProd(`Creare il file vuoto «${n}»`, `In ${dir}.`))) return;
      await fsApi.writeText(fsId, path, "");
      await refresh();
      setSel(new Set([path]));
      anchor.current = path;
      const created = (await fsApi.stat(fsId, path)) ?? { name: n, path, dir: false, link: false, size: 0, modified: null, mode: null, owner: null, group: null };
      setCompareWith(null);
      setEditor({ ...created, name: n, path });
      // The cursor in the editor, ready to type.
      setEditorGoto({ line: 1, n: Date.now() });
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };

  /** Moves items into `dir` (same server). Names already there: skip or keep both. */
  const moveItems = async (items: FsEntry[], dir: string) => {
    const valid = items.filter((e) => parentPath(e.path) !== dir && e.path !== dir && !dir.startsWith(`${e.path}/`));
    if (items.some((e) => e.path === dir || dir.startsWith(`${e.path}/`))) notify("Una cartella non si può spostare dentro sé stessa", "err");
    if (!valid.length) return;
    let existing: Set<string>;
    try {
      existing = new Set((dir === pathRef.current ? entries : await fsApi.list(fsId, dir)).map((e) => e.name));
    } catch (e) {
      return notify(toAppError(e).message, "err");
    }
    const clash = valid.filter((e) => existing.has(e.name));
    let keepBoth = false;
    if (clash.length) {
      const v = await formDialog({
        title: clash.length === 1 ? `«${clash[0].name}» esiste già in ${baseName(dir) || dir}` : `${clash.length} elementi esistono già nella destinazione`,
        body: `${clash
          .slice(0, 8)
          .map((e) => e.name)
          .join(", ")}${conn.production ? `\n\n${prodNote(conn.name)}` : ""}`,
        fields: [
          {
            name: "c",
            label: "Cosa fare",
            options: [
              { value: "rename", label: "Sposta comunque, con un nuovo nome («nome (2)»)" },
              { value: "skip", label: "Salta quelli già presenti" },
            ],
          },
        ],
        confirmLabel: "Sposta",
        danger: conn.production,
      });
      if (!v) return;
      keepBoth = v.c === "rename";
    } else if (
      !(await askProd(`Spostare ${valid.length === 1 ? `«${valid[0].name}»` : `${valid.length} elementi`}`, `In ${dir}.`))
    ) {
      return;
    }
    const taken = new Set(existing);
    const errors: string[] = [];
    let moved = 0;
    setLoading(true);
    for (const e of valid) {
      let name = e.name;
      if (taken.has(name)) {
        if (!keepBoth) continue;
        name = freeName(name, taken);
      }
      taken.add(name);
      try {
        await fsApi.rename(fsId, e.path, joinPath(dir, name));
        followMove(e.path, joinPath(dir, name));
        moved++;
      } catch (err) {
        errors.push(`${e.name}: ${toAppError(err).message}`);
      }
    }
    setLoading(false);
    if (errors.length) notify(errors.join("\n"), "err");
    setSel(new Set());
    setNoteText(moved ? `${moved === 1 ? "Spostato" : `Spostati ${moved} elementi`} in ${dir}` : null);
    await refresh();
  };

  const moveTo = async (items: FsEntry[]) => {
    const v = await formDialog({
      title: items.length === 1 ? `Sposta «${items[0].name}»` : `Sposta ${items.length} elementi`,
      body: "Cartella di destinazione sullo stesso server (percorso completo, o relativo a quella aperta).",
      fields: [{ name: "d", label: "Cartella", value: pathRef.current }],
      confirmLabel: "Sposta",
    });
    let d = v?.d.trim();
    if (!d) return;
    if (d.startsWith("~") && info?.home) d = info.home + d.slice(1);
    if (!d.startsWith("/")) d = joinPath(pathRef.current, d);
    d = d.length > 1 ? d.replace(/\/+$/, "") : d;
    try {
      const st = await fsApi.stat(fsId, d);
      if (!st?.dir) return notify(`Non è una cartella esistente: ${d}`, "err");
    } catch (e) {
      return notify(toAppError(e).message, "err");
    }
    moveItems(items, d);
  };

  const rename = async (e: FsEntry) => {
    const v = await formDialog({ title: `Rinomina «${e.name}»`, fields: [{ name: "n", label: "Nuovo nome", value: e.name }], confirmLabel: "Rinomina" });
    const n = v?.n.trim();
    if (!n || n === e.name) return;
    if (n.includes("/")) return notify("Il nome non può contenere «/»", "err");
    if (!(await askProd(`Rinominare «${e.name}» in «${n}»`))) return;
    try {
      const to = joinPath(parentPath(e.path), n);
      await fsApi.rename(fsId, e.path, to);
      followMove(e.path, to);
      await refresh();
      setSel(new Set([to]));
    } catch (err) {
      notify(toAppError(err).message, "err");
    }
  };

  // ---------- copy, size, archives (on the server itself) ----------

  const what = (items: FsEntry[]) => (items.length === 1 ? `«${items[0].name}»` : `${items.length} elementi`);
  /** Runs a job of the server with its note; undefined when it failed (said) or was cancelled. */
  const runJob = async <T,>(label: string, f: (jobId: string) => Promise<T>): Promise<T | undefined> => {
    const id = crypto.randomUUID();
    setBusy({ id, label });
    try {
      return await f(id);
    } catch (e) {
      const err = toAppError(e);
      if (!/annullato/.test(err.message)) notify(err.message, "err");
      return undefined;
    } finally {
      setBusy((b) => (b?.id === id ? null : b));
    }
  };

  const toClip = (items: FsEntry[], copy: boolean) => {
    setClip({ items, copy });
    setNoteText(`${what(items)} da ${copy ? "copiare" : "spostare"}: apri la cartella di destinazione e premi ⌘V`);
  };
  /** ⌘V / «Incolla qui»: what was cut moves (once), what was copied can be pasted again. */
  const paste = (target: string) => {
    if (!clip) return;
    if (!clip.copy) setClip(null);
    (clip.copy ? copyItems : moveItems)(clip.items, target);
  };

  /** Copies items into `dir` (same server); in their own folder they become «nome copia». */
  const copyItems = async (items: FsEntry[], dir: string) => {
    if (items.some((e) => e.path === dir || dir.startsWith(`${e.path}/`))) return notify("Una cartella non si può copiare dentro sé stessa", "err");
    let existing: Set<string>;
    try {
      existing = new Set((dir === pathRef.current ? entries : await fsApi.list(fsId, dir)).map((e) => e.name));
    } catch (e) {
      return notify(toAppError(e).message, "err");
    }
    const clash = items.filter((e) => parentPath(e.path) !== dir && existing.has(e.name));
    let conflict: "rename" | "skip" = "rename";
    if (clash.length) {
      const v = await formDialog({
        title: clash.length === 1 ? `«${clash[0].name}» esiste già in ${baseName(dir) || dir}` : `${clash.length} elementi esistono già nella destinazione`,
        body: `${clash
          .slice(0, 8)
          .map((e) => e.name)
          .join(", ")}${conn.production ? `\n\n${prodNote(conn.name)}` : ""}`,
        fields: [
          {
            name: "c",
            label: "Cosa fare",
            options: [
              { value: "rename", label: "Copia comunque, con un nuovo nome («nome (2)»)" },
              { value: "skip", label: "Salta quelli già presenti" },
            ],
          },
        ],
        confirmLabel: "Copia",
        danger: conn.production,
      });
      if (!v) return;
      conflict = v.c as "rename" | "skip";
    } else if (!(await askProd(`Copiare ${what(items)}`, `In ${dir}.`))) {
      return;
    }
    const made = await runJob(`Copia di ${what(items)}…`, (id) => fsApi.copy(fsId, items.map((e) => e.path), dir, conflict, id));
    if (!made) return refresh();
    if (dir === pathRef.current) await showNew(made);
    setNoteText(made.length ? `${made.length === 1 ? `Copiato «${baseName(made[0])}»` : `Copiati ${made.length} elementi`} in ${dir}` : "Nessun elemento copiato");
  };

  /** «Comprimi» on an SSH server: .zip or .tar.gz next to the items. */
  const compressRemote = async (items: FsEntry[], zip: boolean) => {
    if (!(await askProd(`Comprimere ${what(items)}`, `In ${pathRef.current}.`))) return;
    const out = await runJob(`Compressione di ${what(items)}…`, (id) => fsApi.compress(fsId, items.map((e) => e.path), zip ? "zip" : "tar.gz", id));
    if (out) await showNew([out]);
  };

  const extract = async (e: FsEntry) => {
    if (!(await askProd(`Estrarre «${e.name}»`, `In ${parentPath(e.path)}.`))) return;
    const out = await runJob(`Estrazione di «${e.name}»…`, (id) => fsApi.extract(fsId, e.path, id));
    if (out) await showNew([out]);
  };

  const dirSize = async (e: FsEntry) => {
    const r = await runJob(`Calcolo della dimensione di «${e.name}»…`, (id) => fsApi.dirSize(fsId, e.path, id));
    if (r) setNoteText(`«${e.name}»: ${fmtSize(r.bytes)}${r.onDisk ? " su disco" : ""} in ${r.files.toLocaleString("it-IT")} file`);
  };

  // ---------- Questo Mac: the Finder's actions ----------

  /** The apps of «Apri con» for the file of the open menu (null while they load). */
  const [openWith, setOpenWith] = useState<{ path: string; apps: OpenWithApp[] | null } | null>(null);
  const menuFile = isLocal && menu?.entry && !menu.entry.dir && (!sel.has(menu.entry.path) || sel.size === 1) ? menu.entry.path : null;
  useEffect(() => {
    if (!menuFile) return;
    let alive = true;
    setOpenWith({ path: menuFile, apps: null });
    macApi
      .openWithApps(menuFile)
      .then((apps) => alive && setOpenWith({ path: menuFile, apps }))
      .catch(() => alive && setOpenWith({ path: menuFile, apps: [] }));
    return () => {
      alive = false;
    };
  }, [menuFile]);
  const mac = (p: Promise<unknown>) => void p.catch(notifyError);
  const openWithItems = (e: FsEntry): MenuItem[] => {
    const apps = openWith?.path === e.path ? openWith.apps : null;
    const label = (a: OpenWithApp) => (
      <span className="flex items-center gap-2">
        {a.icon ? <img src={a.icon} alt="" className="size-4 shrink-0" /> : <span className="size-4 shrink-0" />}
        <span className="truncate">{a.name}</span>
        {a.default && <span className="text-zinc-400">(predefinita)</span>}
      </span>
    );
    const app = (a: OpenWithApp): MenuItem => ({ key: a.path, label: label(a), hint: a.path, onClick: () => mac(macApi.open([e.path], a.path)) });
    const def = apps?.filter((a) => a.default) ?? [];
    const others = apps?.filter((a) => !a.default) ?? [];
    const other: MenuItem = {
      label: "Altra app…",
      onClick: () =>
        void openDialog({ title: `Apri «${e.name}» con`, defaultPath: "/Applications", filters: [{ name: "App", extensions: ["app"] }] }).then((r) => {
          const a = Array.isArray(r) ? r[0] : r;
          if (a) mac(macApi.open([e.path], a));
        }),
    };
    if (!apps) return [{ label: "Caricamento…", disabled: true }, "sep", other];
    return [...def.map(app), ...(def.length && others.length ? ["sep" as const] : []), ...others.map(app), ...(apps.length ? ["sep" as const] : []), other];
  };
  /** After «Duplica» / «Comprimi»: the list again, with the new items selected. */
  const showNew = async (paths: string[]) => {
    await refresh();
    setSel(new Set(paths));
  };
  const duplicate = (items: FsEntry[]) => mac(macApi.duplicate(items.map((e) => e.path)).then(showNew));
  const compress = (items: FsEntry[]) => {
    setNoteText(items.length === 1 ? `Compressione di «${items[0].name}»…` : `Compressione di ${items.length} elementi…`);
    mac(
      macApi
        .compress(items.map((e) => e.path))
        .then((zip) => showNew([zip]))
        .finally(() => setNoteText(null)),
    );
  };

  const remove = async (items: FsEntry[]) => {
    if (!items.length) return;
    const dirs = items.filter((e) => e.dir && !e.link).length;
    const ok = await confirmDialog({
      title: info?.protocol === "local" ? (items.length === 1 ? `Spostare «${items[0].name}» nel Cestino?` : `Spostare ${items.length} elementi nel Cestino?`) : items.length === 1 ? `Eliminare «${items[0].name}»?` : `Eliminare ${items.length} elementi?`,
      body: `${items
        .slice(0, 10)
        .map((e) => e.path)
        .join("\n")}${items.length > 10 ? "\n…" : ""}${dirs && info?.protocol !== "local" ? `\n\n${dirs === 1 ? "La cartella viene eliminata" : "Le cartelle vengono eliminate"} con tutto il contenuto.` : ""}\n${info?.protocol === "local" ? "Si possono ripristinare dal Cestino del Finder." : "Non si può annullare."}${conn.production ? `\n\n${prodNote(conn.name)}` : ""}`,
      confirmLabel: info?.protocol === "local" ? "Sposta nel Cestino" : "Elimina",
      danger: info?.protocol !== "local",
    });
    if (!ok) return;
    setLoading(true);
    try {
      await fsApi.remove(fsId, items.map((e) => e.path), crypto.randomUUID());
      // The open file (or a folder that held it) is gone: its preview closes too.
      if (editor && items.some((e) => editor.path === e.path || editor.path.startsWith(`${e.path}/`))) (setEditor(null), setCompareWith(null), setEditorGoto(undefined));
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
    setSel(new Set());
    await refresh();
  };

  const chmod = async (e: FsEntry) => {
    const v = await formDialog({
      title: `Permessi di «${e.name}»`,
      body: `Attuale: ${modeString(e.mode)} (${(e.mode ?? 0).toString(8).padStart(3, "0")}) · proprietario ${e.owner ?? "?"}:${e.group ?? "?"}`,
      fields: [{ name: "m", label: "Nuovi permessi (es. 644, 0755 o rw-r--r--)", value: (e.mode ?? 0o644).toString(8).padStart(3, "0") }],
      confirmLabel: "Applica",
    });
    if (!v) return;
    const m = parseMode(v.m);
    if (m == null) return notify(`Permessi non validi: ${v.m}`, "err");
    if (!(await askProd(`Cambiare i permessi di «${e.name}»`, `Nuovi permessi: ${modeString(m)}.`))) return;
    try {
      await fsApi.chmod(fsId, e.path, m);
      await refresh();
    } catch (err) {
      notify(toAppError(err).message, "err");
    }
  };

  const openEntry = (e: FsEntry) => (e.dir ? go(e.path) : (setCompareWith(null), setEditorGoto(undefined), setEditor(e)));

  // ---------- selection & keyboard ----------

  const click = (ev: React.MouseEvent, e: FsEntry) => {
    if (ev.metaKey || ev.ctrlKey) {
      const n = new Set(sel);
      if (n.has(e.path)) n.delete(e.path);
      else n.add(e.path);
      setSel(n);
      anchor.current = e.path;
    } else if (ev.shiftKey && anchor.current) {
      const i = shown.findIndex((x) => x.path === anchor.current);
      const j = shown.findIndex((x) => x.path === e.path);
      if (i >= 0 && j >= 0) setSel(new Set(shown.slice(Math.min(i, j), Math.max(i, j) + 1).map((x) => x.path)));
    } else {
      setSel(new Set([e.path]));
      anchor.current = e.path;
    }
  };

  const onKey = (ev: React.KeyboardEvent) => {
    // Keys typed in the Git panel (opened inside the browser) are not for the files: ↑/↓, Delete, Enter…
    if ((ev.target as HTMLElement).closest("input, textarea, .cm-editor, [data-git-panel]")) return;
    const mod = ev.metaKey || ev.ctrlKey;
    if (mod && (ev.key === "=" || ev.key === "+" || ev.key === "-" || ev.key === "0")) {
      ev.preventDefault();
      zoomBy(ev.key === "-" ? -1 : ev.key === "0" ? 0 : 1);
    } else if (mod && ev.key === "ArrowUp") {
      ev.preventDefault();
      go(parentPath(pathRef.current) || "/");
    } else if (ev.key === "Enter" && selected.length === 1) {
      ev.preventDefault();
      openEntry(selected[0]);
    } else if ((ev.key === "Delete" || (mod && ev.key === "Backspace")) && selected.length) {
      ev.preventDefault();
      remove(selected);
    } else if (ev.key === "F2" && selected.length === 1) {
      ev.preventDefault();
      rename(selected[0]);
    } else if (mod && ev.key.toLowerCase() === "x" && selected.length) {
      ev.preventDefault();
      toClip(selected, false);
    } else if (mod && ev.key.toLowerCase() === "c" && selected.length && !window.getSelection()?.toString()) {
      // Text selected in the Markdown preview or the CSV table: ⌘C copies the text.
      ev.preventDefault();
      toClip(selected, true);
    } else if (mod && ev.key.toLowerCase() === "v" && clip) {
      ev.preventDefault();
      paste(selected.length === 1 && selected[0].dir ? selected[0].path : pathRef.current);
    } else if (ev.key === "Escape" && clip) {
      setClip(null);
      setNoteText(null);
    } else if (mod && ev.key.toLowerCase() === "a") {
      ev.preventDefault();
      setSel(new Set(shown.map((e) => e.path)));
    } else if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
      ev.preventDefault();
      const i = shown.findIndex((x) => x.path === anchor.current);
      const j = Math.max(0, Math.min(shown.length - 1, i + (ev.key === "ArrowDown" ? 1 : -1)));
      if (shown[j]) {
        setSel(new Set([shown[j].path]));
        anchor.current = shown[j].path;
        rootRef.current?.querySelector(`[data-fs-path="${CSS.escape(shown[j].path)}"]`)?.scrollIntoView({ block: "nearest" });
      }
    } else if (ev.key === "Backspace" && !mod) {
      ev.preventDefault();
      go(parentPath(pathRef.current) || "/");
    }
  };

  /** ⌘C / ⌘X / ⌘V arriving as clipboard commands (Modifica menu) rather than keys: the same as
   * the keys above. A key already handled is prevented, so its clipboard event never comes. */
  const onClipboard = (ev: React.ClipboardEvent) => {
    if ((ev.target as HTMLElement).closest("input, textarea, .cm-editor, [data-git-panel]") || window.getSelection()?.toString()) return;
    if (ev.type === "paste") {
      if (!clip) return;
      ev.preventDefault();
      paste(selected.length === 1 && selected[0].dir ? selected[0].path : pathRef.current);
    } else if (selected.length) {
      ev.preventDefault();
      toClip(selected, ev.type === "copy");
    }
  };

  // ---------- drag & drop from the Finder ----------

  const uploadRef = useRef(upload);
  uploadRef.current = upload;
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    const targetAt = (x: number, y: number): string | null => {
      const el = elementAtDrop(x, y, rootRef.current);
      return el ? ((el.closest("[data-fs-dir]") as HTMLElement | null)?.dataset.fsDir ?? pathRef.current) : null;
    };
    // Our own files dragged out to the Finder and dropped back here: ignored.
    let ownDrag = false;
    try {
      getCurrentWebview()
        .onDragDropEvent((ev) => {
          const p = ev.payload;
          if (p.type === "enter") ownDrag = p.paths.some(isDragOutPath);
          if (ownDrag && p.type !== "leave" && p.type !== "drop") return;
          if (p.type === "enter" || p.type === "over") setDropDir(targetAt(p.position.x, p.position.y));
          else if (p.type === "leave") {
            ownDrag = false;
            setDropDir(null);
          } else if (p.type === "drop") {
            setDropDir(null);
            if (ownDrag || p.paths.some(isDragOutPath)) return void (ownDrag = false);
            const dir = targetAt(p.position.x, p.position.y);
            if (dir != null) uploadRef.current(p.paths, dir);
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
  }, []);

  // ---------- drag out to the Finder ----------

  const dragOut = useRef<{ x0: number; y0: number; items: FsEntry[]; started: boolean; released: boolean; out?: boolean; jobId?: string } | null>(null);
  const [prep, setPrep] = useState<{ x: number; y: number; label: string; jobId?: string } | null>(null);
  const jobs = useJobs();
  const prepJob = prep?.jobId ? jobs.find((j) => j.id === prep.jobId) : undefined;

  const beginDragOut = async (d: NonNullable<typeof dragOut.current>, x: number, y: number) => {
    const items = d.items;
    const known = items.filter((e) => !e.dir).reduce((a, e) => a + e.size, 0);
    if (known > MAX_DRAG_BYTES) {
      notify(`Troppo grande da trascinare (${fmtSize(known)}): usa «Scarica».`, "warn");
      return;
    }
    const label = items.length === 1 ? items[0].name : `${items.length} elementi`;
    setPrep({ x, y, label });
    try {
      const dir = await dragTempDir();
      const id = await fsApi.download(fsId, `⇱ ${label} (trascinamento)`, items.map((e) => e.path), dir, "overwrite");
      d.jobId = id;
      setPrep((p) => p && { ...p, jobId: id });
      if (d.released) cancelJob(id);
      const job = await whenJobEnds(id);
      if (job?.status === "failed") notify(job.error ?? "Trascinamento non riuscito", "err");
      if (job) dismissJob(id);
      if (job?.status !== "done" || d.released) return;
      await startNativeDrag(
        items.map((e) => localJoin(dir, e.name)),
        items.every((e) => e.dir),
      );
    } catch (e) {
      notify(toAppError(e).message, "err");
    } finally {
      setPrep(null);
    }
  };

  /** Internal drag (move into a folder) while the pointer is inside the window. */
  const [moving, setMoving] = useState<{ x: number; y: number; label: string; target: string | null } | null>(null);

  /** Folder under the pointer where the dragged items can go (null = none / not allowed). */
  const moveTargetAt = (x: number, y: number, items: FsEntry[]): string | null => {
    const el = document.elementFromPoint(x, y);
    if (!el || !rootRef.current?.contains(el)) return null;
    const dir = (el.closest("[data-fs-dir]") as HTMLElement | null)?.dataset.fsDir;
    if (!dir) return null;
    if (items.some((e) => e.path === dir || dir.startsWith(`${e.path}/`))) return null;
    if (items.every((e) => parentPath(e.path) === dir)) return null;
    return dir;
  };

  const rowDrag = (e: FsEntry) => ({
    onPointerDown: (ev: React.PointerEvent) => {
      if (ev.button !== 0 || ev.metaKey || ev.ctrlKey || ev.shiftKey) return;
      dragOut.current = { x0: ev.clientX, y0: ev.clientY, items: sel.has(e.path) ? selected : [e], started: false, released: false };
    },
    onPointerMove: (ev: React.PointerEvent) => {
      const d = dragOut.current;
      if (!d || !(ev.buttons & 1)) return;
      if (!d.started) {
        if (Math.hypot(ev.clientX - d.x0, ev.clientY - d.y0) <= 6) return;
        d.started = true;
        // Keep receiving the pointer while it leaves the window, to know when it is released.
        ev.currentTarget.setPointerCapture(ev.pointerId);
        if (!sel.has(e.path)) setSel(new Set([e.path]));
      }
      if (d.out) {
        setPrep((p) => p && { ...p, x: Math.min(Math.max(ev.clientX, 8), window.innerWidth - 220), y: Math.min(Math.max(ev.clientY, 8), window.innerHeight - 60) });
        return;
      }
      const inside = ev.clientX > 2 && ev.clientY > 2 && ev.clientX < window.innerWidth - 2 && ev.clientY < window.innerHeight - 2;
      if (inside) {
        // Inside the window: move into a folder of the list or of the path bar.
        const target = moveTargetAt(ev.clientX, ev.clientY, d.items);
        setDropDir(target);
        setMoving({ x: ev.clientX, y: ev.clientY, label: d.items.length === 1 ? d.items[0].name : `${d.items.length} elementi`, target });
      } else {
        // Leaving the window: download for a drag to the Finder.
        d.out = true;
        setMoving(null);
        setDropDir(null);
        beginDragOut(d, Math.min(Math.max(ev.clientX, 8), window.innerWidth - 220), Math.min(Math.max(ev.clientY, 8), window.innerHeight - 60));
      }
    },
    onPointerUp: (ev: React.PointerEvent) => {
      const d = dragOut.current;
      dragOut.current = null;
      if (!d?.started) return;
      if (d.out) {
        d.released = true;
        if (d.jobId) cancelJob(d.jobId);
        return;
      }
      const target = moveTargetAt(ev.clientX, ev.clientY, d.items);
      setMoving(null);
      setDropDir(null);
      if (target) moveItems(d.items, target);
    },
  });

  // ---------- menu ----------

  const menuItems = (entry: FsEntry | null): MenuItem[] => {
    const items = entry ? (sel.has(entry.path) ? selected : [entry]) : [];
    const one = items.length === 1 ? items[0] : null;
    const out: MenuItem[] = [];
    if (one) out.push({ label: one.dir ? "Apri" : "Apri / modifica", onClick: () => openEntry(one), hint: "Invio" });
    if (isLocal && one && !one.dir) {
      out.push({ label: "Apri con", children: openWithItems(one) });
      out.push({ label: "Anteprima rapida", onClick: () => mac(macApi.quickLook(one.path)) });
    }
    if (isLocal && items.length) out.push({ label: "Mostra nel Finder", onClick: () => mac(macApi.reveal(items.map((e) => e.path))) }, "sep");
    if (items.length === 2 && items.every((e) => !e.dir))
      out.push({
        label: "Confronta i due file",
        hint: `${items[0].name} ↔ ${items[1].name}`,
        onClick: () => {
          setCompareWith(items[1].path);
          setEditorGoto(undefined);
          setEditor(items[0]);
        },
      });
    if (items.length) {
      out.push({ label: items.length === 1 ? "Scarica…" : `Scarica ${items.length} elementi…`, onClick: () => download(items) });
      if (one) out.push({ label: "Rinomina…", onClick: () => rename(one), hint: "F2" });
      out.push({ label: items.length === 1 ? "Duplica" : `Duplica ${items.length} elementi`, onClick: () => (isLocal ? duplicate(items) : copyItems(items, pathRef.current)), hint: "«nome copia», accanto all'originale" });
      const zipName = items.length === 1 ? items[0].name : "Archivio";
      if (isLocal) out.push({ label: items.length === 1 ? `Comprimi «${items[0].name}»` : `Comprimi ${items.length} elementi`, onClick: () => compress(items), hint: `${zipName}.zip` });
      else if (info?.protocol === "sftp")
        out.push({
          label: items.length === 1 ? `Comprimi «${items[0].name}»` : `Comprimi ${items.length} elementi`,
          children: [
            { label: ".zip", hint: `${zipName}.zip`, onClick: () => compressRemote(items, true) },
            { label: ".tar.gz", hint: `${zipName}.tar.gz`, onClick: () => compressRemote(items, false) },
          ],
        });
      if (one && !one.dir && isArchive(one.name) && info?.protocol !== "s3") out.push({ label: `Estrai «${one.name}»`, onClick: () => extract(one), hint: "accanto all'archivio" });
      out.push({ label: items.length === 1 ? "Sposta in…" : `Sposta ${items.length} elementi in…`, onClick: () => moveTo(items), hint: "o trascina su una cartella" });
      out.push({ label: "Copia", hint: "⌘C, poi ⌘V nella cartella di destinazione", onClick: () => toClip(items, true) });
      out.push({ label: "Taglia", hint: "⌘X, poi ⌘V nella cartella di destinazione", onClick: () => toClip(items, false) });
      if (one && info?.canChmod) out.push({ label: "Permessi…", onClick: () => chmod(one) });
      out.push({ label: "Copia percorso", onClick: () => navigator.clipboard.writeText(items.map((e) => e.path).join("\n")) });
      out.push({ label: items.length === 1 ? "Copia nome" : "Copia nomi", onClick: () => navigator.clipboard.writeText(items.map((e) => e.name).join("\n")) });
      if (one?.dir && !one.link) out.push({ label: "Dimensione…", hint: "spazio occupato e numero di file", onClick: () => dirSize(one) });
      out.push("sep", { label: items.length === 1 ? "Elimina…" : `Elimina ${items.length} elementi…`, onClick: () => remove(items), hint: "⌘⌫" }, "sep");
    }
    const dir = one?.dir ? one.path : pathRef.current;
    if (clip) {
      const target = one?.dir ? one.path : pathRef.current;
      out.push({ label: `Incolla qui (${clip.copy ? "copia" : "sposta"} ${what(clip.items)})`, hint: `⌘V · ${baseName(target) || target}`, onClick: () => paste(target) });
    }
    out.push(
      { label: "Nuovo file…", onClick: newFile },
      { label: "Nuova cartella…", onClick: mkdir },
      { label: `Carica file in ${baseName(dir) || dir}…`, onClick: () => openDialog({ multiple: true, title: "File da caricare" }).then((r) => r && upload(Array.isArray(r) ? r : [r], dir)) },
      ...(termConnId ? [{ label: `Apri terminale in ${baseName(dir) || dir}`, onClick: () => terminalHere(dir) }] : []),
      ...(isLocal && !entry ? [{ label: "Mostra la cartella nel Finder", onClick: () => mac(macApi.open([pathRef.current])) }] : []),
      { label: "Aggiorna", onClick: refresh },
    );
    return out;
  };

  // ---------- render ----------

  const crumbs = useMemo(() => {
    const parts = path.split("/").filter(Boolean);
    return [{ label: "/", path: "/" }, ...parts.map((p, i) => ({ label: p, path: "/" + parts.slice(0, i + 1).join("/") }))];
  }, [path]);

  const th = (key: SortKey, label: string, i: number, right = false) => (
    <th
      className={`relative cursor-pointer px-2 py-1 font-medium select-none hover:bg-zinc-200 dark:hover:bg-zinc-800 ${right ? "text-right" : "text-left"}`}
      onClick={() => setSort((s) => ({ key, asc: s.key === key ? !s.asc : true }))}
    >
      {label}
      {sort.key === key && <span className="ml-1 text-zinc-400">{sort.asc ? "▲" : "▼"}</span>}
      {tc.handle(i)}
    </th>
  );

  return (
    <div ref={rootRef} className="flex h-full flex-col outline-none" tabIndex={0} onKeyDown={onKey} onCopy={onClipboard} onCut={onClipboard} onPaste={onClipboard}>
      {/* @container: in a narrow pane (Affianca) the path keeps the first row and the actions wrap below. */}
      <div className="bar @container flex flex-wrap items-center gap-1 border-b border-zinc-200 px-2 py-1.5 dark:border-zinc-800">
        <button className="btn px-1.5" disabled={!back.length} title="Indietro" onClick={() => {
          const p = back[back.length - 1];
          list(p).then((ok) => ok && (setBack((b) => b.slice(0, -1)), setFwd((f) => [pathRef.current, ...f].filter((x) => x !== p)), setSel(new Set())));
        }}>
          <ArrowLeft className="size-4" />
        </button>
        <button className="btn px-1.5" disabled={!fwd.length} title="Avanti" onClick={() => {
          const p = fwd[0];
          const from = pathRef.current;
          list(p).then((ok) => ok && (setFwd((f) => f.slice(1)), setBack((b) => [...b, from]), setSel(new Set())));
        }}>
          <ArrowRight className="size-4" />
        </button>
        <button className="btn px-1.5" disabled={path === "/"} title="Cartella superiore (⌘↑)" onClick={() => go(parentPath(path) || "/")}>
          <ArrowUp className="size-4" />
        </button>
        <button className="btn px-1.5" disabled={!info?.home} title={`Home (${info?.home ?? ""})`} onClick={() => info && go(info.home)}>
          <Home className="size-4" />
        </button>
        {editingPath != null ? (
          <form
            className="min-w-32 flex-1"
            onSubmit={(e) => {
              e.preventDefault();
              const p = editingPath.trim();
              setEditingPath(null);
              if (p) go(p.startsWith("~") && info ? info.home + p.slice(1) : p);
            }}
          >
            <input className="field w-full py-0.5 font-mono text-xs" autoFocus value={editingPath} onChange={(e) => setEditingPath(e.target.value)} onBlur={() => setEditingPath(null)} onKeyDown={(e) => e.key === "Escape" && setEditingPath(null)} />
          </form>
        ) : (
          <div
            className="flex min-w-32 flex-1 cursor-text items-center overflow-hidden rounded px-1 font-mono text-xs hover:bg-zinc-100 dark:hover:bg-zinc-800"
            title={`${path} · clic per scrivere un percorso`}
            onClick={(e) => e.target === e.currentTarget && setEditingPath(path)}
          >
            {crumbs.map((c, i) => (
              // Short of room the folders above shrink first: the current one stays readable.
              <span key={c.path} className={`flex items-center ${i === crumbs.length - 1 ? "max-w-full min-w-0 shrink-0" : "min-w-6 shrink"}`}>
                {i > 1 && <span className="px-0.5 text-zinc-400">/</span>}
                <button
                  data-fs-dir={c.path}
                  className={`truncate rounded px-1 py-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700 ${dropDir === c.path && c.path !== path ? "bg-sky-500/20 ring-1 ring-sky-500" : ""} ${i === crumbs.length - 1 ? "font-semibold" : ""}`}
                  onClick={() => go(c.path)}
                >
                  {c.label}
                </button>
              </span>
            ))}
            <span className="min-w-4 flex-1 self-stretch" onClick={() => setEditingPath(path)} />
          </div>
        )}
        {loading && <Loader2 className="size-4 shrink-0 animate-spin text-zinc-400" />}
        <div className="h-0 basis-full @3xl:hidden" />
        <GitBadge git={git} open={gitShown} onClick={() => (gitShown ? toggleGit() : (setGitOpen(true), store("files:git", "1")))} />
        <div className="relative">
          <Search className="pointer-events-none absolute top-1/2 left-1.5 size-3.5 -translate-y-1/2 text-zinc-400" />
          <input className="field w-28 pl-6 text-xs @3xl:w-36" placeholder="Filtra" value={filter} onChange={(e) => setFilter(e.target.value)} />
        </div>
        <button className="btn px-1.5" title={hidden ? "Nascondi i file nascosti (.env, .git…)" : "Mostra i file nascosti"} onClick={() => (setHidden(!hidden), store("files:hidden", hidden ? "0" : "1"))}>
          {hidden ? <Eye className="size-4" /> : <EyeOff className="size-4" />}
        </button>
        <button className="btn px-1.5" title="Aggiorna" onClick={refresh}>
          <RefreshCw className="size-4" />
        </button>
        {termConnId && (
          <button className="btn px-1.5" title="Apri un terminale in questa cartella" onClick={() => terminalHere(pathRef.current)}>
            <SquareTerminal className="size-4" />
          </button>
        )}
        <button className="btn px-1.5" title="Nuovo file" onClick={newFile}>
          <FilePlus className="size-4" />
        </button>
        <button className="btn px-1.5" title="Nuova cartella" onClick={mkdir}>
          <FolderPlus className="size-4" />
        </button>
        <button className="btn" title="Carica file (o trascinali qui dal Finder)" onClick={() => pickUpload(false)}>
          <Upload className="size-4" /> <span className="hidden @3xl:inline">Carica</span>
        </button>
        <button className="btn px-1.5" title="Carica cartelle" onClick={() => pickUpload(true)}>
          <FolderUp className="size-4" />
        </button>
        <button className="btn" disabled={!selected.length} title="Scarica la selezione" onClick={() => download(selected)}>
          <Download className="size-4" /> <span className="hidden @3xl:inline">Scarica</span>
        </button>
      </div>
      {error && (
        <div className="flex items-start gap-2 bg-red-50 px-3 py-2 text-xs text-red-800 select-text dark:bg-red-950 dark:text-red-300">
          <span className="flex-1 whitespace-pre-wrap">{error}</span>
          <button className="underline" onClick={() => setError(null)}>
            chiudi
          </button>
        </div>
      )}
      <div className="flex min-h-0 flex-1">
      <div
        className={`min-h-0 min-w-0 flex-1 overflow-auto ${dropDir === path ? "bg-sky-500/5 ring-2 ring-sky-500 ring-inset" : ""}`}
        onContextMenu={(e) => {
          e.preventDefault();
          setMenu({ x: e.clientX, y: e.clientY, entry: null });
        }}
        onClick={(e) => e.target === e.currentTarget && setSel(new Set())}
      >
        {/* CSS zoom scales text, icons, rows and columns together. */}
        <table ref={tc.tableRef} className="table-fixed text-xs" style={{ ...tc.tableStyle, zoom }}>
          <colgroup>{tc.cols}</colgroup>
          <thead className="sticky top-0 z-10 bg-zinc-100 dark:bg-zinc-900">
            <tr>
              {th("name", "Nome", 0)}
              {th("size", "Dimensione", 1, true)}
              {th("modified", "Modificato", 2)}
              {th("mode", "Permessi", 3)}
              {th("owner", "Proprietario", 4)}
            </tr>
          </thead>
          <tbody>
            {shown.map((e) => {
              const on = sel.has(e.path);
              return (
                <tr
                  key={e.path}
                  data-fs-path={e.path}
                  data-fs-dir={e.dir ? e.path : undefined}
                  className={`cursor-default select-none ${clip && !clip.copy && clip.items.some((c) => c.path === e.path) ? "opacity-50" : ""} ${on ? "bg-sky-100 dark:bg-sky-900/50" : "hover:bg-zinc-50 dark:hover:bg-zinc-800/50"} ${dropDir === e.path ? "bg-sky-500/20 outline outline-1 outline-sky-500" : ""}`}
                  onClick={(ev) => click(ev, e)}
                  onDoubleClick={() => openEntry(e)}
                  {...rowDrag(e)}
                  onContextMenu={(ev) => {
                    ev.preventDefault();
                    ev.stopPropagation();
                    if (!sel.has(e.path)) setSel(new Set([e.path]));
                    anchor.current = e.path;
                    setMenu({ x: ev.clientX, y: ev.clientY, entry: e });
                  }}
                >
                  <td className="truncate px-2 py-0.5" title={e.target ? `${e.name} → ${e.target}` : e.name}>
                    <span className="flex items-center gap-1.5">
                      {e.dir ? <Folder className="size-3.5 shrink-0 text-sky-600" /> : <FileIcon className="size-3.5 shrink-0 text-zinc-400" />}
                      <span className={`truncate ${e.name.startsWith(".") ? "text-zinc-500" : ""}`}>{e.name}</span>
                      {e.link && <span className="shrink-0 truncate text-zinc-400">→ {e.target}</span>}
                    </span>
                  </td>
                  <td className="px-2 py-0.5 text-right text-zinc-500 tabular-nums">{e.dir ? "" : fmtSize(e.size)}</td>
                  <td className="truncate px-2 py-0.5 text-zinc-500 tabular-nums">{fmtDate(e.modified)}</td>
                  <td className="px-2 py-0.5 font-mono text-zinc-500">{modeString(e.mode)}</td>
                  <td className="truncate px-2 py-0.5 text-zinc-500">{e.owner ? `${e.owner}${e.group && e.group !== e.owner ? `:${e.group}` : ""}` : ""}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
        {!loading && !error && !shown.length && (
          <p className="p-6 text-center text-xs text-zinc-500">{entries.length ? "Nessun elemento corrisponde al filtro (o sono tutti nascosti)." : "Cartella vuota. Trascina qui dei file dal Finder per caricarli."}</p>
        )}
      </div>
      {gitShown && <GitPanel conn={conn} fsId={fsId} git={git} onClose={toggleGit} onOpenFile={(p, line) => void openFromGit(p, line)} onShowDir={(d) => void go(d)} />}
      </div>
      <div className="flex items-center gap-3 border-t border-zinc-200 px-3 py-1 text-[11px] text-zinc-500 dark:border-zinc-800">
        <span>
          {shown.length} elementi{selected.length ? ` · ${selected.length} selezionati` : ""}
          {selected.some((e) => !e.dir) ? ` · ${fmtSize(selected.filter((e) => !e.dir).reduce((a, e) => a + e.size, 0))}` : ""}
        </span>
        {busy && (
          <span className="min-w-0 truncate text-sky-600" title={busy.label}>
            {busy.label}
            <button className="ml-2 underline" onClick={() => void cancelJob(busy.id)}>
              annulla
            </button>
          </span>
        )}
        {noteText && !busy && (
          <span className="min-w-0 truncate text-sky-600" title={noteText}>
            {noteText}
            {clip && noteText.endsWith("premi ⌘V") && (
              <button className="ml-2 underline" onClick={() => (setClip(null), setNoteText(null))}>
                annulla
              </button>
            )}
          </span>
        )}
        <span className="flex-1" />
        <span className="flex items-center gap-0.5" title="Dimensione dell'elenco (⌘+ / ⌘− / ⌘0 con l'elenco selezionato)">
          <button className="rounded px-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => zoomBy(-1)}>
            −
          </button>
          <button className="w-9 rounded tabular-nums hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => zoomBy(0)}>
            {Math.round(zoom * 100)}%
          </button>
          <button className="rounded px-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => zoomBy(1)}>
            +
          </button>
        </span>
        <span className="truncate">{info?.server}</span>
      </div>
      {editor && (
        <FileEditor
          key={`${editor.path}|${compareWith ?? ""}`}
          fsId={fsId}
          entry={editor}
          protocol={info?.protocol}
          conn={conn}
          compareWith={compareWith ? { fsId, path: compareWith } : undefined}
          goto={editorGoto}
          onClose={() => (setEditor(null), setCompareWith(null), setEditorGoto(undefined), setEditorUnsaved(false))}
          onSaved={refresh}
          onDirty={(d) => {
            editorDirty.current = d;
            setEditorUnsaved(d);
          }}
        />
      )}
      {moving && (
        <div
          className={`pointer-events-none fixed z-50 rounded-md px-2.5 py-1.5 text-xs shadow-lg ${moving.target ? "bg-sky-600 text-white" : "bg-zinc-900 text-white dark:bg-zinc-100 dark:text-zinc-900"}`}
          style={{ left: moving.x + 14, top: moving.y + 14 }}
        >
          {moving.target ? `Sposta ${moving.label} in ${baseName(moving.target) || moving.target}` : moving.label}
          {!moving.target && <div className="text-[10px] opacity-70">su una cartella per spostare · fuori dalla finestra per il Finder</div>}
        </div>
      )}
      {prep && (
        <div className="pointer-events-none fixed z-50 rounded-md bg-zinc-900 px-2.5 py-1.5 text-xs text-white shadow-lg dark:bg-zinc-100 dark:text-zinc-900" style={{ left: prep.x + 14, top: prep.y + 14 }}>
          Preparo {prep.label}…{prepJob?.total ? ` ${Math.round((prepJob.bytes / prepJob.total) * 100)}%` : ""}
          <div className="text-[10px] opacity-70">tieni premuto: poi trascina sul Finder</div>
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menuItems(menu.entry)} onClose={() => setMenu(null)} />}
    </div>
  );
}
