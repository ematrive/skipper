/** «Changes» of the Git panel: files in stage, changed, untracked and in conflict; diff or blame of one; commit. */
import { invoke } from "@tauri-apps/api/core";
import { Check, ChevronDown, ChevronRight, ChevronsDownUp, ChevronsUpDown, FileText, Folder, List, ListTree, Minus, MoreHorizontal, Plus, Sparkles, Undo2 } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { usePaneSize } from "../../lib/colwidths";
import { notify } from "../../lib/notify";
import { treeDirs, treeRows, type TreeRow } from "../../lib/pathTree";
import { setSetting, useSettings } from "../../lib/settings";
import { clipboardWrite } from "../terminal/TerminalPane";
import type { GitFile, GitRepoRef, GitStatus } from "./gitApi";
import type { ConnectionConfig } from "../../lib/api";
import { stripFence } from "../../lib/ai";
import { AiButton } from "../ai/AiButton";
import { openAiPanel } from "../ai/AiPanel";
import { gitApi } from "./gitApi";
import { fsApi } from "../files/fsApi";
import { toAppError } from "../../lib/api";
import { useAiBlocked } from "../ai/AiButton";
import { GitBlame, GitFileDiff, type DiffSpec } from "./GitFileDiff";
import type { GitAct } from "./GitPanel";

type Area = "conflict" | "staged" | "unstaged" | "untracked";
/** `enter`: reached with the diff's arrows, the cursor goes on the first (1) or last (-1) change. */
type Sel = { path: string; area: Area; mode: "diff" | "blame"; enter?: 1 | -1 };

const LETTER: Record<string, string> = { M: "modified", A: "added", D: "deleted", R: "renamed", C: "copied", T: "type changed", U: "conflict", "?": "untracked" };
/** As in JetBrains: new green, modified blue, untracked (not in Git yet) red. Letter and name. */
const COLOR: Record<string, string> = {
  M: "text-sky-600 dark:text-sky-400",
  A: "text-emerald-600 dark:text-emerald-400",
  D: "text-red-600 dark:text-red-400",
  R: "text-sky-600 dark:text-sky-400",
  C: "text-sky-600 dark:text-sky-400",
  T: "text-sky-600 dark:text-sky-400",
  U: "text-red-600 dark:text-red-400",
  "?": "text-red-600 dark:text-red-400",
};
/** Message, amend, ticks and closed folders («area:path») of each repository («connId|top»), while the app is open. */
const drafts = new Map<string, { msg: string; amend: boolean; ticked: string[]; collapsed: string[] }>();

/** A commit made: the other panels of the same repository (the other side of «Affianca», File / Terminale) drop the same draft. */
const COMMITTED = "connector:git-committed";

const dirOf = (p: string) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : "");

export function GitChanges({ conn, draftKey, fsId, production, onReload, onFileHistory, status, repo, act, busy, onOpenFile, onShowDir }: { conn: ConnectionConfig; draftKey: string; /** File system of the repository: a reverted block is saved through it. */ fsId: string; production: boolean; onReload: () => void; /** History of one file in the History tab. */ onFileHistory: (rel: string) => void; status: GitStatus; repo: GitRepoRef; act: GitAct; busy: boolean; onOpenFile: (rel: string, line?: number) => void; onShowDir: (rel: string) => void }) {
  const { size, handle } = usePaneSize("git:changes", { axis: "y", def: 300, min: 120, max: 900 });
  const [sel, setSel] = useState<Sel | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [msg, setMsg] = useState(() => drafts.get(draftKey)?.msg ?? "");
  const [amend, setAmend] = useState(() => drafts.get(draftKey)?.amend ?? false);
  /** Files of Changes and Untracked ticked for the next commit (the staged ones always go). */
  const [ticked, setTicked] = useState<Set<string>>(() => new Set(drafts.get(draftKey)?.ticked ?? []));
  const lastTick = useRef<string | null>(null);
  const tree = useSettings().gitChangesTree;
  /** Closed folders of the tree view, as «area:path». */
  const [collapsed, setCollapsed] = useState<Set<string>>(() => new Set(drafts.get(draftKey)?.collapsed ?? []));
  useEffect(() => {
    drafts.set(draftKey, { msg, amend, ticked: [...ticked], collapsed: [...collapsed] });
  }, [draftKey, msg, amend, ticked, collapsed]);
  useEffect(() => {
    const on = (e: Event) => {
      if ((e as CustomEvent<string>).detail !== draftKey) return;
      setMsg("");
      setAmend(false);
      setTicked(new Set());
    };
    window.addEventListener(COMMITTED, on);
    return () => window.removeEventListener(COMMITTED, on);
  }, [draftKey]);

  const groups = useMemo(() => {
    const f = status.files;
    return {
      conflict: f.filter((x) => x.conflict),
      staged: f.filter((x) => !x.conflict && !x.untracked && x.x !== " "),
      unstaged: f.filter((x) => !x.conflict && !x.untracked && x.y !== " "),
      untracked: f.filter((x) => x.untracked),
    } satisfies Record<Area, GitFile[]>;
  }, [status.files]);

  // Ticks of files no longer in Changes or Untracked (committed, staged, discarded) go.
  const tickable = useMemo(() => [...groups.unstaged, ...groups.untracked].map((f) => f.path), [groups]);
  /** Rows of each group in the tree view (null in the list view). */
  const trees = useMemo(() => {
    if (!tree) return null;
    const of = (area: Area) => {
      const closed = new Set([...collapsed].filter((k) => k.startsWith(`${area}:`)).map((k) => k.slice(area.length + 1)));
      return treeRows(groups[area], (f) => f.path, closed);
    };
    return { conflict: of("conflict"), staged: of("staged"), unstaged: of("unstaged"), untracked: of("untracked") } satisfies Record<Area, TreeRow<GitFile>[]>;
  }, [tree, groups, collapsed]);
  /** Tickable files in the order shown, for ⇧-click ranges (the tree hides closed folders). */
  const visibleOrder = useMemo(() => (trees ? [...trees.unstaged, ...trees.untracked].flatMap((r) => (r.kind === "file" ? [r.item.path] : [])) : tickable), [trees, tickable]);
  /** Every file in the order shown (in the tree also those of closed folders): ↑/↓ and the diff's arrows go through it. */
  const order = useMemo(
    () =>
      (["conflict", "staged", "unstaged", "untracked"] as const).flatMap((area) =>
        (tree ? treeRows(groups[area], (f) => f.path, new Set()).flatMap((r) => (r.kind === "file" ? [r.item] : [])) : groups[area]).map((f) => ({ path: f.path, area })),
      ),
    [tree, groups],
  );
  const listRef = useRef<HTMLDivElement>(null);
  /** Selects a file of `order` (opening its closed folders) and shows its row. */
  const pick = (to: { path: string; area: Area }, enter?: 1 | -1) => {
    setSel((s) => ({ path: to.path, area: to.area, mode: s?.mode === "blame" && !enter ? "blame" : "diff", enter }));
    if (tree) setCollapsed((c) => ([...c].some((k) => k.startsWith(`${to.area}:`) && to.path.startsWith(`${k.slice(to.area.length + 1)}/`)) ? new Set([...c].filter((k) => !(k.startsWith(`${to.area}:`) && to.path.startsWith(`${k.slice(to.area.length + 1)}/`)))) : c));
    requestAnimationFrame(() => listRef.current?.querySelector(`[data-git-row="${CSS.escape(`${to.area}:${to.path}`)}"]`)?.scrollIntoView({ block: "nearest" }));
  };
  const selIdx = sel ? order.findIndex((o) => o.path === sel.path && o.area === sel.area) : -1;
  const near = (dir: 1 | -1) => (selIdx < 0 ? undefined : order[selIdx + dir]);
  const onKey = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).closest("input, textarea, .cm-editor") || e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      e.stopPropagation();
      const to = selIdx < 0 ? order[e.key === "ArrowDown" ? 0 : order.length - 1] : near(e.key === "ArrowDown" ? 1 : -1);
      if (to) pick(to);
    } else if (e.key === "Enter" && sel && !(e.target as HTMLElement).closest("button")) {
      const f = groups[sel.area].find((x) => x.path === sel.path);
      if (f && !deleted(f, sel.area)) (e.preventDefault(), e.stopPropagation(), onOpenFile(f.path));
    }
  };
  useEffect(() => {
    const ok = new Set(tickable);
    setTicked((t) => ([...t].every((p) => ok.has(p)) ? t : new Set([...t].filter((p) => ok.has(p)))));
  }, [tickable]);
  const tick = (path: string, on: boolean, range: boolean) => {
    setTicked((t) => {
      const n = new Set(t);
      let paths = [path];
      const a = lastTick.current ? visibleOrder.indexOf(lastTick.current) : -1;
      const b = visibleOrder.indexOf(path);
      if (range && a >= 0 && b >= 0) paths = visibleOrder.slice(Math.min(a, b), Math.max(a, b) + 1);
      for (const p of paths) on ? n.add(p) : n.delete(p);
      return n;
    });
    lastTick.current = path;
  };

  // The selected file left its group (staged, committed…).
  useEffect(() => {
    if (sel && !groups[sel.area].some((f) => f.path === sel.path)) setSel(null);
  }, [groups, sel]);

  const letter = (f: GitFile, area: Area) => (area === "staged" ? f.x : area === "conflict" ? "U" : area === "untracked" ? "?" : f.y);
  const deleted = (f: GitFile, area: Area) => letter(f, area) === "D";
  /** Added to Git with «Aggiungi a Git» (`add -N`): new, in Changes, not staged yet. */
  const intent = (f: GitFile) => !f.untracked && !f.conflict && f.x === " " && f.y === "A";
  /** The file exists in the last commit (can go back to it). */
  const inHead = (f: GitFile) => !!status.head && !f.untracked && !intent(f) && f.x !== "A" && f.x !== "R" && f.x !== "C";

  const spec = (f: GitFile, area: Area): DiffSpec => {
    switch (area) {
      case "staged":
        return { path: f.path, beforePath: f.orig ?? undefined, before: status.head && f.x !== "A" ? "HEAD" : undefined, after: f.x === "D" ? undefined : "" };
      case "unstaged":
        return { path: f.path, before: "", after: f.y === "D" ? undefined : null };
      case "untracked":
        return { path: f.path, before: undefined, after: null };
      default:
        return { path: f.path, before: status.head ? "HEAD" : undefined, after: null };
    }
  };

  const stage = (paths: string[], what: string) => act({ type: "stage", paths }, { title: "Stage", label: "Stage", ok: `${what}: staged` });
  const unstage = (paths: string[], what: string) => act({ type: "unstage", paths }, { title: "Unstage", label: "Unstage", ok: `${what}: unstaged` });
  const addToGit = (paths: string[], what: string) => act({ type: "addIntent", paths }, { title: "Aggiungi a Git", label: "Aggiungi", ok: `${what}: aggiunto a Git, ora è in Changes` });
  const removeFromGit = (paths: string[], what: string) => act({ type: "unstage", paths }, { title: "Togli da Git", label: "Togli", ok: `${what}: tolto da Git, torna tra gli Untracked` });
  const discard = (f: GitFile) =>
    act(
      { type: "discard", paths: [f.path] },
      { confirm: "always", title: `Discard changes di ${f.path}?`, detail: "Il file torna com'era nell'ultimo commit: le modifiche (anche quelle staged) vanno perse e non si recuperano.", label: "Discard", ok: `${f.path} riportato all'ultimo commit` },
    );

  /** Ticked files that can go back to the last commit (not the untracked ones). */
  const discardable = groups.unstaged.filter((f) => ticked.has(f.path) && inHead(f));
  const discardMany = (list: GitFile[]) =>
    act(
      { type: "discard", paths: list.map((f) => f.path) },
      { confirm: "always", title: `Discard changes di ${list.length} file?`, detail: `${list.map((f) => f.path).join("\n")}\n\nI file tornano com'erano nell'ultimo commit: le modifiche (anche quelle staged) vanno perse e non si recuperano.`, label: "Discard", ok: `${list.length} file riportati all'ultimo commit` },
    );

  const aiBlocked = useAiBlocked(conn);
  /** The Assistente proposes the file without conflict markers; saved only after a confirmation. */
  const resolveAi = async (f: GitFile) => {
    let t;
    try {
      t = await gitApi.text(repo, null, f.path);
    } catch (e) {
      return notify(toAppError(e).message, "err");
    }
    if (t.binary || t.tooBig || t.missing) return notify(`${f.path}: ${t.missing ? "il file non c'è" : t.binary ? "file binario" : "file troppo grande"}, nessuna proposta possibile`, "err");
    const secret = await invoke<string | null>("ai_secret_file", { path: f.path }).catch(() => null);
    if (secret) return notify(`${f.path} contiene segreti (${secret}): non viene mandato all'Assistente, risolvilo nell'editor`, "err");
    const original = t.text;
    const abs = `${status.top.replace(/\/$/, "")}/${f.path}`;
    openAiPanel({
      title: `Risolvi ${f.path}`,
      task: "resolveConflict",
      context: original,
      contextLabel: `${f.path} con i segni di conflitto`,
      production,
      raw: true,
      insert: {
        label: "Salva come file risolto",
        run: async (answer) => {
          // Claude may still wrap the file in a fence: removed only when the file itself doesn't start with one.
          const text = answer.trimStart().startsWith("```") && !original.trimStart().startsWith("```") ? stripFence(answer) : answer.replace(/^\n+/, "");
          if (/^(<{7}|={7}|>{7})( |$)/m.test(text)) throw new Error("La proposta contiene ancora segni di conflitto: non la salvo");
          if (!text.trim()) throw new Error("La proposta è vuota: non la salvo");
          const body = original.endsWith("\n") && !text.endsWith("\n") ? `${text}\n` : text;
          const detail = `${f.path}\n\nIl file viene sovrascritto con la versione proposta da Claude (${body.split("\n").length} righe); quella di prima resta nella cronologia locale del file.\n\nNon viene segnato come risolto: controlla il diff e poi premi Mark as resolved.`;
          const ok = production ? await confirmProd({ action: "Salvare la proposta", target: conn.name, detail, button: "Salva" }) : await confirmDialog({ title: "Salvare la proposta?", body: detail, confirmLabel: "Salva" });
          if (!ok) return;
          await fsApi.writeText(fsId, abs, body, original);
          onReload();
          setSel({ path: f.path, area: "conflict", mode: "diff" });
          notify(`${f.path}: proposta salvata, controlla il diff`);
        },
      },
    });
  };

  const tickedUntracked = groups.untracked.filter((f) => ticked.has(f.path)).map((f) => f.path);
  const rowMenu = (f: GitFile, area: Area, x: number, y: number) => {
    const items: MenuItem[] = [
      ...(area === "conflict" && !aiBlocked ? [{ label: "✨ Proponi una risoluzione", hint: "Assistente", onClick: () => void resolveAi(f) }, "sep" as const] : []),
      { label: "Diff", onClick: () => setSel({ path: f.path, area, mode: "diff" }) },
      ...(!deleted(f, area) && !f.untracked ? [{ label: "Blame", onClick: () => setSel({ path: f.path, area, mode: "blame" as const }) }] : []),
      ...(!deleted(f, area) ? [{ label: "Apri nell'editor", onClick: () => onOpenFile(f.path) }] : []),
      { label: "Mostra la cartella nei File", onClick: () => onShowDir(dirOf(f.path)) },
      ...(!f.untracked ? [{ label: "History del file", onClick: () => onFileHistory(f.path) }] : []),
      "sep",
      ...(area === "untracked" ? [{ label: "Aggiungi a Git", hint: "in Changes", onClick: () => void addToGit([f.path], f.path) }] : []),
      ...(area === "unstaged" && intent(f) ? [{ label: "Togli da Git", hint: "torna Untracked", onClick: () => void removeFromGit([f.path], f.path) }] : []),
      ...(area === "staged" ? [{ label: "Unstage", onClick: () => void unstage(f.orig ? [f.path, f.orig] : [f.path], f.path) }] : [{ label: area === "conflict" ? "Mark as resolved" : "Stage", onClick: () => void stage([f.path], f.path) }]),
      ...(inHead(f) && area !== "untracked" ? [{ label: "Discard changes…", onClick: () => void discard(f) }] : []),
      "sep",
      { label: "Copia il percorso", onClick: () => void clipboardWrite(`${status.top.replace(/\/$/, "")}/${f.path}`).then(() => notify("Percorso copiato")) },
      ...(ticked.size > 1
        ? [
            "sep" as const,
            { label: `Stage dei ${ticked.size} file spuntati`, onClick: () => void stage([...ticked], `${ticked.size} file`) },
            ...(tickedUntracked.length > 1 ? [{ label: `Aggiungi a Git i ${tickedUntracked.length} file Untracked spuntati`, onClick: () => void addToGit(tickedUntracked, `${tickedUntracked.length} file`) }] : []),
            ...(discardable.length
              ? [{ label: `Discard dei ${discardable.length} file spuntati…`, onClick: () => void discardMany(discardable) }]
              : []),
          ]
        : []),
    ];
    setMenu({ x, y, items });
  };

  /** A file; in the tree view `depth` indents it and `treeName` replaces name and folder. */
  const row = (f: GitFile, area: Area, depth?: number, treeName?: string) => {
    const l = letter(f, area);
    const on = sel?.path === f.path && sel.area === area;
    const name = treeName ?? f.path.replace(/\/$/, "").split("/").pop() + (f.path.endsWith("/") ? "/" : "");
    const dir = treeName === undefined ? dirOf(f.path.replace(/\/$/, "")) : "";
    return (
      <div
        key={`${area}:${f.path}`}
        data-git-row={`${area}:${f.path}`}
        className={`group flex h-6 shrink-0 cursor-default items-center gap-1.5 px-2 ${on ? "bg-sky-100 dark:bg-sky-900/50" : "hover:bg-zinc-50 dark:hover:bg-zinc-800/50"}`}
        style={depth !== undefined ? { paddingLeft: 8 + depth * 14 + 14 } : undefined}
        onClick={() => setSel({ path: f.path, area, mode: "diff" })}
        onDoubleClick={() => !deleted(f, area) && onOpenFile(f.path)}
        onContextMenu={(e) => (e.preventDefault(), rowMenu(f, area, e.clientX, e.clientY))}
        title={`${f.orig ? `${f.orig} → ` : ""}${f.path} · ${LETTER[l] ?? l}`}
      >
        {(area === "unstaged" || area === "untracked") && (
          <input
            type="checkbox"
            className="shrink-0"
            checked={ticked.has(f.path)}
            title="Includi nel prossimo commit (⇧-clic: un intervallo)"
            onClick={(e) => (e.stopPropagation(), tick(f.path, !ticked.has(f.path), e.shiftKey))}
            onChange={() => {}}
          />
        )}
        <span className={`w-3 shrink-0 text-center font-mono font-bold ${COLOR[l] ?? "text-zinc-500"}`}>{l}</span>
        <span className={`truncate ${COLOR[l] ?? ""} ${l === "D" ? "line-through opacity-70" : ""}`}>{name}</span>
        <span className="min-w-0 flex-1 truncate text-zinc-400">{f.orig ? `← ${f.orig}` : dir}</span>
        <span className="hidden shrink-0 items-center gap-0.5 group-hover:flex">
          {area === "conflict" && !aiBlocked && (
            <button className="rounded p-0.5 text-violet-600 hover:bg-violet-100 dark:text-violet-400 dark:hover:bg-violet-900/40" title="Proponi una risoluzione con l'Assistente" onClick={(e) => (e.stopPropagation(), void resolveAi(f))}>
              <Sparkles className="size-3.5" />
            </button>
          )}
          {!deleted(f, area) && (
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Apri nell'editor" onClick={(e) => (e.stopPropagation(), onOpenFile(f.path))}>
              <FileText className="size-3.5" />
            </button>
          )}
          {inHead(f) && area !== "untracked" && (
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Discard changes (torna all'ultimo commit)" disabled={busy} onClick={(e) => (e.stopPropagation(), void discard(f))}>
              <Undo2 className="size-3.5" />
            </button>
          )}
          {area === "staged" ? (
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Unstage" disabled={busy} onClick={(e) => (e.stopPropagation(), void unstage(f.orig ? [f.path, f.orig] : [f.path], f.path))}>
              <Minus className="size-3.5" />
            </button>
          ) : (
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title={area === "conflict" ? "Mark as resolved (stage)" : "Stage"} disabled={busy} onClick={(e) => (e.stopPropagation(), void stage([f.path], f.path))}>
              {area === "conflict" ? <Check className="size-3.5" /> : <Plus className="size-3.5" />}
            </button>
          )}
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Altre azioni" onClick={(e) => (e.stopPropagation(), rowMenu(f, area, e.clientX, e.clientY))}>
            <MoreHorizontal className="size-3.5" />
          </button>
        </span>
      </div>
    );
  };

  const toggleDir = (area: Area, path: string) =>
    setCollapsed((c) => {
      const n = new Set(c);
      const k = `${area}:${path}`;
      n.has(k) ? n.delete(k) : n.add(k);
      return n;
    });
  const tickMany = (paths: string[], on: boolean) =>
    setTicked((t) => {
      const n = new Set(t);
      for (const p of paths) on ? n.add(p) : n.delete(p);
      return n;
    });
  /** Paths for an unstage: a renamed file also needs its old path. */
  const unstagePaths = (list: GitFile[]) => list.flatMap((f) => (f.orig ? [f.path, f.orig] : [f.path]));

  const dirMenu = (r: Extract<TreeRow<GitFile>, { kind: "dir" }>, area: Area, x: number, y: number) => {
    const n = r.items.length;
    const what = `${r.path}/ (${n} file)`;
    const back = area === "unstaged" ? r.items.filter(inHead) : [];
    const items: MenuItem[] = [
      area === "staged" ? { label: `Unstage dei ${n} file`, onClick: () => void unstage(unstagePaths(r.items), what) } : { label: area === "conflict" ? `Mark as resolved dei ${n} file` : `Stage dei ${n} file`, onClick: () => void stage(r.items.map((f) => f.path), what) },
      ...(back.length ? [{ label: `Discard dei ${back.length} file…`, onClick: () => void discardMany(back) }] : []),
      "sep",
      { label: "Mostra la cartella nei File", onClick: () => onShowDir(r.path) },
      { label: "Copia il percorso", onClick: () => void clipboardWrite(`${status.top.replace(/\/$/, "")}/${r.path}`).then(() => notify("Percorso copiato")) },
    ];
    setMenu({ x, y, items });
  };

  const dirRow = (r: Extract<TreeRow<GitFile>, { kind: "dir" }>, area: Area) => {
    const open = !collapsed.has(`${area}:${r.path}`);
    const all = r.items.every((f) => ticked.has(f.path));
    const some = !all && r.items.some((f) => ticked.has(f.path));
    return (
      <div
        key={`${area}:dir:${r.path}`}
        className="group flex h-6 shrink-0 cursor-default items-center gap-1 px-2 hover:bg-zinc-50 dark:hover:bg-zinc-800/50"
        style={{ paddingLeft: 8 + r.depth * 14 }}
        onClick={() => toggleDir(area, r.path)}
        onContextMenu={(e) => (e.preventDefault(), dirMenu(r, area, e.clientX, e.clientY))}
        title={`${r.path}/ · ${r.items.length} file`}
      >
        {open ? <ChevronDown className="size-3.5 shrink-0 text-zinc-400" /> : <ChevronRight className="size-3.5 shrink-0 text-zinc-400" />}
        {(area === "unstaged" || area === "untracked") && (
          <input
            type="checkbox"
            className="shrink-0"
            checked={all}
            ref={(el) => {
              if (el) el.indeterminate = some;
            }}
            title="Spunta o togli tutti i file della cartella"
            onClick={(e) => (e.stopPropagation(), tickMany(r.items.map((f) => f.path), !all))}
            onChange={() => {}}
          />
        )}
        <Folder className="size-3.5 shrink-0 text-zinc-400" />
        <span className="truncate">{r.name}</span>
        <span className="min-w-0 flex-1 truncate text-zinc-400">{r.items.length}</span>
        <span className="hidden shrink-0 items-center gap-0.5 group-hover:flex">
          {area === "staged" ? (
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Unstage della cartella" disabled={busy} onClick={(e) => (e.stopPropagation(), void unstage(unstagePaths(r.items), `${r.path}/`))}>
              <Minus className="size-3.5" />
            </button>
          ) : (
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title={area === "conflict" ? "Mark as resolved dei file della cartella" : "Stage della cartella"} disabled={busy} onClick={(e) => (e.stopPropagation(), void stage(r.items.map((f) => f.path), `${r.path}/`))}>
              {area === "conflict" ? <Check className="size-3.5" /> : <Plus className="size-3.5" />}
            </button>
          )}
          <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Altre azioni" onClick={(e) => (e.stopPropagation(), dirMenu(r, area, e.clientX, e.clientY))}>
            <MoreHorizontal className="size-3.5" />
          </button>
        </span>
      </div>
    );
  };

  const section = (area: Area, title: string, action?: { label: string; run: () => void }) => {
    const list = groups[area];
    if (!list.length) return null;
    return (
      <div key={area}>
        <div className={`sticky top-0 z-10 flex items-center gap-2 bg-zinc-100 px-2 py-0.5 text-[11px] font-semibold dark:bg-zinc-900 ${area === "conflict" ? "text-red-600" : "text-zinc-600 dark:text-zinc-400"}`}>
          {(area === "unstaged" || area === "untracked") && (
            <input
              type="checkbox"
              checked={list.every((f) => ticked.has(f.path))}
              ref={(el) => {
                if (el) el.indeterminate = list.some((f) => ticked.has(f.path)) && !list.every((f) => ticked.has(f.path));
              }}
              title="Spunta o togli tutti"
              onChange={(e) =>
                setTicked((t) => {
                  const n = new Set(t);
                  for (const f of list) e.target.checked ? n.add(f.path) : n.delete(f.path);
                  return n;
                })
              }
            />
          )}
          <span className="min-w-0 flex-1 truncate" title={title}>
            {title} <span className="font-normal text-zinc-400">{list.length}</span>
          </span>
          {action && (
            <button className="shrink-0 font-normal whitespace-nowrap text-sky-600 hover:underline disabled:opacity-50" disabled={busy} onClick={action.run}>
              {action.label}
            </button>
          )}
        </div>
        {trees ? trees[area].map((r) => (r.kind === "dir" ? dirRow(r, area) : row(r.item, area, r.depth, r.name))) : list.map((f) => row(f, area))}
      </div>
    );
  };

  const toStage = [...groups.unstaged, ...groups.untracked].map((f) => f.path);
  const staged = groups.staged.length;
  const paths = tickable.filter((p) => ticked.has(p));
  const count = staged + paths.length;
  // Nothing staged nor ticked: the commit takes every file of the list (after a confirmation).
  const all = !amend && !count;
  const canCommit = !busy && (amend || (!!msg.trim() && (count > 0 || tickable.length > 0))) && !groups.conflict.length;
  const why = groups.conflict.length
    ? "Risolvi prima i conflitti"
    : amend
      ? "Amend (⌘↩)"
      : !msg.trim()
        ? "Scrivi il messaggio del commit"
        : all
          ? tickable.length
            ? `Nessun file spuntato: commit di tutti i ${tickable.length} file (⌘↩)`
            : "Nessuna modifica da committare"
          : `Commit di ${count} file (⌘↩)`;
  const commit = async () => {
    if (all) {
      const list = tickable.slice(0, 15).join("\n") + (tickable.length > 15 ? `\n… e altri ${tickable.length - 15}` : "");
      const ok = await confirmDialog({ title: `Commit di tutti i ${tickable.length} file?`, body: `Non hai spuntato nessun file: il commit include tutti quelli di Changes e Untracked.\n\n${list}`, confirmLabel: "Commit di tutti" });
      if (!ok) return;
    }
    const ok = await act({ type: "commit", message: msg, amend, paths: all ? tickable : paths }, { title: amend ? "Amend dell'ultimo commit?" : "Commit", detail: amend ? "L'ultimo commit viene sostituito: se era già stato inviato al remoto, il push verrà rifiutato." : undefined, label: "Commit", ok: amend ? "Amend fatto" : "Commit fatto" });
    if (ok) window.dispatchEvent(new CustomEvent(COMMITTED, { detail: draftKey }));
  };
  const selFile = sel ? groups[sel.area].find((f) => f.path === sel.path) : undefined;
  /** The files of the next commit, as the Commit button would take them. */
  const aiSource = () => gitApi.aiContext(repo, { kind: "commit", paths: all && !amend ? tickable : paths, amend });
  const nothing = !amend && !count && !tickable.length ? "Nessuna modifica da descrivere" : null;
  const review = () =>
    openAiPanel({
      title: "Revisione delle modifiche",
      task: "reviewDiff",
      context: aiSource,
      contextLabel: `diff di ${count || tickable.length} file`,
      production: !!conn.production,
    });

  return (
    // Focusable: a click on a row puts the focus here, so ↑/↓ reach onKey (and not the File browser).
    <div className="flex h-full min-h-0 flex-col text-xs outline-none" tabIndex={-1} onKeyDown={onKey}>
      <div className="relative flex min-h-0 shrink-0 flex-col border-b border-zinc-200 dark:border-zinc-800" style={{ height: selFile ? size : undefined, flex: selFile ? undefined : "1 1 0%", maxHeight: selFile ? "calc(100% - 4rem)" : undefined }}>
        {status.files.length > 0 && (
          <div className="flex shrink-0 items-center justify-end gap-0.5 border-b border-zinc-200 px-1 py-0.5 text-zinc-500 dark:border-zinc-800">
            {tree && (
              <>
                <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Espandi tutto" onClick={() => setCollapsed(new Set())}>
                  <ChevronsUpDown className="size-3.5" />
                </button>
                <button
                  className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700"
                  title="Comprimi tutto"
                  onClick={() => setCollapsed(new Set((Object.keys(groups) as Area[]).flatMap((a) => treeDirs(groups[a], (f) => f.path).map((d) => `${a}:${d}`))))}
                >
                  <ChevronsDownUp className="size-3.5" />
                </button>
              </>
            )}
            <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title={tree ? "Mostra come elenco" : "Mostra per cartelle"} onClick={() => setSetting("gitChangesTree", !tree)}>
              {tree ? <List className="size-3.5" /> : <ListTree className="size-3.5" />}
            </button>
          </div>
        )}
        <div ref={listRef} className="min-h-0 flex-1 overflow-auto">
          {!status.files.length && <p className="p-3 text-zinc-500">Working tree clean: nessuna differenza dall'ultimo commit.</p>}
          {section("conflict", "Conflicts")}
          {section("staged", "Staged", { label: "Unstage all", run: () => void unstage(unstagePaths(groups.staged), `${staged} file`) })}
          {section("unstaged", "Changes", { label: "Stage all", run: () => void stage(toStage, `${toStage.length} file`) })}
          {section("untracked", status.untrackedAll ? "Untracked" : "Untracked (cartelle nuove come una voce)", groups.unstaged.length ? undefined : { label: "Stage all", run: () => void stage(toStage, `${toStage.length} file`) })}
        </div>
        <div className="space-y-1 border-t border-zinc-200 p-2 dark:border-zinc-800">
          <div className="relative">
          <textarea
            className="field h-14 w-full resize-none pr-6 text-xs"
            placeholder={amend ? "Nuovo messaggio (vuoto = lascia quello di prima)" : "Messaggio del commit"}
            value={msg}
            onChange={(e) => setMsg(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && (e.metaKey || e.ctrlKey) && canCommit && void commit()}
          />
          <span className="absolute top-1 right-1 flex flex-col gap-0.5">
            <AiButton
              task="commitMessage"
              conn={conn}
              context={aiSource}
              disabled={nothing}
              title={`Scrivi il messaggio con l'Assistente, dai ${count ? `${count} file del commit` : `${tickable.length} file (nessuno spuntato: tutti)`}`}
              onText={(t) => setMsg(stripFence(t))}
              onDone={(t) => setMsg(stripFence(t))}
            />
          </span>
          </div>
          <div className="flex items-center gap-2">
            <label className="flex items-center gap-1 text-zinc-500" title="Sostituisce l'ultimo commit con lo stage attuale (git commit --amend)">
              <input type="checkbox" checked={amend} disabled={!status.head} onChange={(e) => setAmend(e.target.checked)} /> Amend
            </label>
            <AiButton
              task="reviewDiff"
              conn={conn}
              context={async () => ({ text: "" })}
              disabled={nothing}
              title="Rivedi con l'Assistente le modifiche del commit: bug, segreti, debug dimenticato"
              className="inline-flex items-center gap-1 rounded px-1 text-violet-600 hover:bg-violet-100 disabled:opacity-40 dark:text-violet-400 dark:hover:bg-violet-900/40"
              onPanel={review}
            >
              Rivedi
            </AiButton>
            <span className="min-w-0 flex-1 truncate text-zinc-400" title="Autore dei commit (git config user.name / user.email)">
              {status.userName || status.userEmail ? `${status.userName} <${status.userEmail}>` : <span className="text-amber-600">autore non configurato</span>}
            </span>
            <button className="btn btn-primary px-2 py-0.5 text-xs" disabled={!canCommit} onClick={() => void commit()} title={why}>
              {count ? `Commit (${count} file)` : all && tickable.length && msg.trim() ? "Commit di tutti" : "Commit"}
            </button>
          </div>
        </div>
        {selFile && handle}
      </div>
      {sel && selFile && (
        <div className="flex min-h-0 flex-1 flex-col">
          <div className="flex items-center gap-2 border-b border-zinc-200 px-2 py-0.5 text-[11px] text-zinc-500 dark:border-zinc-800">
            <span className="min-w-0 flex-1 truncate font-mono" title={sel.path}>
              {sel.path}
            </span>
            <button className={sel.mode === "diff" ? "font-semibold text-zinc-800 dark:text-zinc-200" : "hover:underline"} onClick={() => setSel({ ...sel, mode: "diff" })}>
              {sel.area === "staged" ? "Staged vs HEAD" : sel.area === "unstaged" ? "Working tree vs staged" : "Diff"}
            </button>
            {!deleted(selFile, sel.area) && !selFile.untracked && (
              <button className={sel.mode === "blame" ? "font-semibold text-zinc-800 dark:text-zinc-200" : "hover:underline"} onClick={() => setSel({ ...sel, mode: "blame" })}>
                Blame
              </button>
            )}
          </div>
          <div className="min-h-0 flex-1">{sel.mode === "blame" ? <GitBlame repo={repo} path={sel.path} /> : <GitFileDiff
                repo={repo}
                spec={spec(selFile, sel.area)}
                openAt={deleted(selFile, sel.area) ? undefined : (line) => onOpenFile(sel.path, line)}
                blameLine={sel.area === "unstaged" && !deleted(selFile, sel.area)}
                nav={selIdx < 0 ? undefined : { pos: `${selIdx + 1}/${order.length}`, enter: sel.enter, prev: near(-1) && (() => pick(near(-1)!, -1)), next: near(1) && (() => pick(near(1)!, 1)) }}
                revert={
                  sel.area === "unstaged" && selFile.y !== "D"
                    ? { fsId, path: `${status.top.replace(/\/$/, "")}/${sel.path}`, production, target: conn.name, onSaved: onReload, onRevertAll: inHead(selFile) ? () => void discard(selFile) : undefined }
                    : undefined
                }
              />}</div>
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  );
}
