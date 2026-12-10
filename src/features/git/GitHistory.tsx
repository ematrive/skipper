/**
 * «History» of the Git panel: the commits with the branch graph (200 at a time, up to 2000), the
 * unpushed ones marked, search, the history of one file; a commit's message, files and their diff;
 * branch, tag or checkout from a commit.
 */
import { ArrowLeft, ChevronDown, Loader2, MoreHorizontal, Search, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { toAppError } from "../../lib/api";
import { MenuBackdrop, ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { usePaneSize } from "../../lib/colwidths";
import { formDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";
import { clipboardWrite } from "../terminal/TerminalPane";
import { gitApi, type GitChange, type GitCommit, type GitRepoRef, type GitStatus } from "./gitApi";
import { GitFileDiff } from "./GitFileDiff";
import type { ConnectionConfig } from "../../lib/api";
import { AiButton, useAiBlocked } from "../ai/AiButton";
import { openAiPanel } from "../ai/AiPanel";
import type { GitAct } from "./GitPanel";
import { GRAPH_COLORS, layout, reachable, type GraphRow } from "./graph";

/** A button with a list of checkboxes (branches, authors): more than one can be chosen. */
function MultiPick({ label, title, options, value, onChange }: { label: string; title: string; options: { value: string; label: string; hint?: string }[]; value: string[]; onChange: (v: string[]) => void }) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const needle = q.trim().toLowerCase();
  const list = needle ? options.filter((o) => `${o.label} ${o.hint ?? ""}`.toLowerCase().includes(needle)) : options;
  const toggle = (v: string, on: boolean) => onChange(on ? [...value, v] : value.filter((x) => x !== v));
  return (
    <span className="relative shrink-0">
      <button
        className={`flex items-center gap-0.5 rounded px-1 ${value.length ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
        title={value.length ? `${title}: ${value.map((v) => options.find((o) => o.value === v)?.label ?? v).join(", ")}` : title}
        onClick={() => setOpen(!open)}
      >
        {label}
        {value.length > 0 && ` (${value.length})`}
        <ChevronDown className="size-3" />
      </button>
      {open && (
        <>
          <MenuBackdrop onClose={() => setOpen(false)} />
          <div className="absolute top-full right-0 z-50 mt-1 flex w-64 flex-col rounded-md border border-zinc-200 bg-white p-1 text-xs shadow-lg dark:border-zinc-700 dark:bg-zinc-900" onKeyDown={(e) => e.key === "Escape" && setOpen(false)}>
            <input className="field mb-1 h-6 py-0 text-xs" placeholder="Filtra…" value={q} autoFocus onChange={(e) => setQ(e.target.value)} />
            <div className="max-h-64 overflow-auto">
              {list.map((o) => (
                <label key={o.value} className="flex cursor-pointer items-center gap-1.5 rounded px-1.5 py-0.5 hover:bg-zinc-100 dark:hover:bg-zinc-800" title={o.hint ? `${o.label} ${o.hint}` : o.label}>
                  <input type="checkbox" checked={value.includes(o.value)} onChange={(e) => toggle(o.value, e.target.checked)} />
                  <span className="truncate">{o.label}</span>
                  {o.hint && <span className="min-w-0 flex-1 truncate text-right text-zinc-400">{o.hint}</span>}
                </label>
              ))}
              {!list.length && <p className="px-1.5 py-1 text-zinc-500">Nessuno.</p>}
            </div>
            {value.length > 0 && (
              <button className="mt-1 rounded px-1.5 py-0.5 text-left text-sky-600 hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={() => onChange([])}>
                Togli il filtro
              </button>
            )}
          </div>
        </>
      )}
    </span>
  );
}

const COL = 12;
const MAX_COLS = 8;
/** The graph cell of a row: lines from the top edge to the dot and from the dot to the bottom edge. */
function GraphCell({ row, head, merge, width }: { row: GraphRow; head: boolean; merge: boolean; width: number }) {
  const x = (i: number) => 6 + Math.min(i, MAX_COLS - 1) * COL;
  const seg = (x1: number, y1: number, x2: number, y2: number) => (x1 === x2 ? `M${x1} ${y1}V${y2}` : `M${x1} ${y1}C${x1} ${(y1 + y2) / 2} ${x2} ${(y1 + y2) / 2} ${x2} ${y2}`);
  const c = GRAPH_COLORS[row.color];
  return (
    <svg width={width} height={24} className="shrink-0 overflow-visible" aria-hidden>
      {row.up.map((l, i) => (
        <path key={`u${i}`} d={seg(x(l.from), 0, x(l.to), 12)} stroke={GRAPH_COLORS[l.color]} strokeWidth={1.5} fill="none" />
      ))}
      {row.down.map((l, i) => (
        <path key={`d${i}`} d={seg(x(l.from), 12, x(l.to), 24)} stroke={GRAPH_COLORS[l.color]} strokeWidth={1.5} fill="none" />
      ))}
      {head ? (
        <circle cx={x(row.col)} cy={12} r={4.5} fill={c} stroke="currentColor" strokeWidth={1.5} className="text-white dark:text-zinc-950" />
      ) : merge ? (
        <circle cx={x(row.col)} cy={12} r={3.5} fill="var(--graph-bg, transparent)" stroke={c} strokeWidth={2} className="[--graph-bg:#fff] dark:[--graph-bg:#09090b]" />
      ) : (
        <circle cx={x(row.col)} cy={12} r={3.5} fill={c} />
      )}
    </svg>
  );
}

const when = (t: number) => {
  const d = new Date(t * 1000);
  const days = (Date.now() - d.getTime()) / 86_400_000;
  return days < 1 ? d.toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" }) : d.toLocaleDateString("it-IT", { day: "2-digit", month: "2-digit", year: days > 300 ? "2-digit" : undefined });
};
/** Same colors as Changes: new green, modified blue, deleted red. */
const COLOR: Record<string, string> = { M: "text-sky-600 dark:text-sky-400", A: "text-emerald-600 dark:text-emerald-400", D: "text-red-600 dark:text-red-400", R: "text-sky-600 dark:text-sky-400", C: "text-sky-600 dark:text-sky-400", T: "text-sky-600 dark:text-sky-400" };

export function GitHistory({ conn, repo, status, act, path, onClearPath }: { conn: ConnectionConfig; repo: GitRepoRef; status: GitStatus; act: GitAct; /** History of one file (relative path). */ path?: string; onClearPath: () => void }) {
  const { size, handle } = usePaneSize("git:history", { axis: "y", def: 280, min: 100, max: 900 });
  const [all, setAll] = useState(false);
  const [commits, setCommits] = useState<GitCommit[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sel, setSel] = useState<GitCommit | null>(null);
  const [files, setFiles] = useState<GitChange[] | null>(null);
  const [file, setFile] = useState<GitChange | null>(null);
  /** The file was reached with the diff's arrows: cursor on its first (1) or last (-1) change. */
  const [enter, setEnter] = useState<1 | -1 | undefined>(undefined);
  const showFile = (f: GitChange, dir?: 1 | -1) => (setEnter(dir), setFile(f));
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [limit, setLimit] = useState(200);
  const [query, setQuery] = useState("");
  const [body, setBody] = useState<string | null>(null);
  /** Only these branches (instead of the current one or All branches). */
  const [branches, setBranches] = useState<string[]>([]);
  /** Only these authors (emails). */
  const [authors, setAuthors] = useState<string[]>([]);
  const [branchList, setBranchList] = useState<{ value: string; label: string; hint?: string }[]>([]);
  /** Authors met in the history (email → name), for the menu. */
  const [people, setPeople] = useState<Map<string, string>>(new Map());
  const headKey = `${status.head}|${status.branch}`;
  const filterKey = `${branches.join("\0")}|${authors.join("\0")}`;

  useEffect(() => setLimit(200), [path, all, filterKey]);
  useEffect(() => {
    let alive = true;
    gitApi.refs(repo).then(
      (r) =>
        alive &&
        setBranchList(
          r
            .filter((x) => x.kind !== "tag")
            .sort((a, b) => Number(b.current) - Number(a.current) || (a.kind === b.kind ? b.time - a.time : a.kind === "local" ? -1 : 1))
            .map((x) => ({ value: x.name, label: x.name, hint: x.current ? "attuale" : x.kind === "remote" ? "remote" : undefined })),
        ),
      () => {},
    );
    return () => {
      alive = false;
    };
  }, [repo.connId, repo.top, repo.trusted, headKey]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    let alive = true;
    setError(null);
    gitApi
      .log(repo, all, path, limit, branches, authors)
      .then((c) => {
        if (!alive) return;
        setCommits(c);
        setPeople((m) => {
          const missing = c.filter((x) => !m.has(x.email));
          if (!missing.length) return m;
          const n = new Map(m);
          for (const x of missing) n.set(x.email, x.author);
          return n;
        });
      })
      .catch((e) => alive && setError(toAppError(e).message));
    return () => {
      alive = false;
    };
  }, [repo.connId, repo.top, repo.trusted, all, headKey, path, limit, filterKey]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    setBody(null);
    if (!sel) return;
    let alive = true;
    gitApi.commitBody(repo, sel.hash).then(
      (b) => alive && setBody(b),
      () => {},
    );
    return () => {
      alive = false;
    };
  }, [sel?.hash]); // eslint-disable-line react-hooks/exhaustive-deps

  const needle = query.trim().toLowerCase();
  const shown = useMemo(
    () => (!commits || !needle ? commits : commits.filter((c) => [c.subject, c.author, c.email, c.hash, c.refs].some((v) => v.toLowerCase().includes(needle)))),
    [commits, needle],
  );
  // The graph needs every commit in order: not with a search, nor for one file (parents outside the list).
  // Nor with an author filter (the commits in between are missing).
  const graph = useMemo(() => (commits && !needle && !path && !authors.length ? layout(commits) : null), [commits, needle, path, authors.length]);
  const peopleList = useMemo(() => [...people].map(([email, name]) => ({ value: email, label: name, hint: email })).sort((a, b) => a.label.localeCompare(b.label)), [people]);
  const graphWidth = graph ? 6 + Math.min(Math.max(1, ...graph.map((r) => r.width)), MAX_COLS) * COL : 0;
  /** Commits on HEAD not yet on the upstream (among the loaded ones). */
  const unpushed = useMemo(() => {
    if (!commits || !status.upstream || !status.ahead) return new Set<string>();
    const head = commits.find((c) => /(^|, )HEAD( ->|$|,)/.test(c.refs));
    const up = commits.find((c) => c.refs.split(",").some((r) => r.trim() === status.upstream));
    if (!head) return new Set<string>();
    const pushed = up ? reachable(commits, up.hash) : new Set<string>();
    return new Set([...reachable(commits, head.hash)].filter((h) => !pushed.has(h)));
  }, [commits, status.upstream, status.ahead]);
  const index = useMemo(() => new Map((commits ?? []).map((c, i) => [c.hash, i])), [commits]);

  useEffect(() => {
    setFiles(null);
    setFile(null);
    if (!sel) return;
    let alive = true;
    gitApi
      .commitFiles(repo, sel.hash, sel.parents[0] ?? null)
      .then((f) => alive && setFiles(f))
      .catch((e) => alive && (setError(toAppError(e).message), setFiles([])));
    return () => {
      alive = false;
    };
  }, [sel?.hash]); // eslint-disable-line react-hooks/exhaustive-deps

  const askName = async (title: string, label: string, confirmLabel: string) => (await formDialog({ title, fields: [{ name: "n", label, placeholder: label === "Nome del tag" ? "v1.2.0" : "feature/nome" }], confirmLabel }))?.n.trim();

  const aiBlocked = useAiBlocked(conn);
  const explain = (c: GitCommit) =>
    openAiPanel({ title: `Spiega ${c.short}: ${c.subject}`, task: "explainCommit", context: () => gitApi.aiContext(repo, { kind: "show", rev: c.hash }), contextLabel: `messaggio e diff di ${c.short}` });
  const commitMenu = (c: GitCommit, x: number, y: number) =>
    setMenu({
      x,
      y,
      items: [
        { label: "Copia hash", hint: c.short, onClick: () => void clipboardWrite(c.hash).then(() => notify("Hash copiato")) },
        ...(aiBlocked ? [] : [{ label: "✨ Spiega con l'Assistente", hint: "Claude Code", onClick: () => explain(c) }]),
        "sep",
        {
          label: "New branch da qui…",
          onClick: async () => {
            const n = await askName(`New branch da ${c.short}`, "Nome del branch", "Crea e fai checkout");
            if (n) await act({ type: "createBranch", name: n, start: c.hash, checkout: true }, { title: "New branch", label: "Crea", ok: `Branch ${n} creato` });
          },
        },
        {
          label: "New tag qui…",
          onClick: async () => {
            const n = await askName(`Tag su ${c.short}`, "Nome del tag", "Crea il tag");
            if (n) await act({ type: "tag", name: n, target: c.hash }, { title: "New tag", label: "Crea", ok: `Tag ${n} creato (resta locale finché non fai push dei tag dal terminale)` });
          },
        },
        "sep",
        {
          label: `Cherry-pick su ${status.branch ?? "HEAD"}…`,
          hint: "Copia le modifiche di questo commit in un nuovo commit sul branch attuale",
          disabled: status.detached,
          onClick: () =>
            void act(
              { type: "cherryPick", hash: c.hash, mainline: c.parents.length > 1 ? 1 : null },
              {
                title: `Cherry-pick di ${c.short}?`,
                detail: `Le modifiche del commit «${c.subject}» diventano un nuovo commit su ${status.branch}.${c.parents.length > 1 ? " È un merge: si prendono le modifiche rispetto al primo parent (-m 1)." : ""} Con modifiche non committate che toccano gli stessi file git si ferma; se ci sono conflitti, una barra gialla permette di continuare o annullare.`,
                label: "Cherry-pick",
                ok: `Cherry-pick di ${c.short} fatto`,
              },
            ),
        },
        {
          label: "Revert…",
          hint: "Un nuovo commit che annulla le modifiche di questo",
          disabled: status.detached,
          onClick: () =>
            void act(
              { type: "revert", hash: c.hash, mainline: c.parents.length > 1 ? 1 : null },
              {
                title: `Revert di ${c.short}?`,
                detail: `Crea un nuovo commit che annulla le modifiche di «${c.subject}». La history non viene riscritta: il commit originale resta.${c.parents.length > 1 ? " È un merge: si annulla rispetto al primo parent (-m 1)." : ""} Se ci sono conflitti, una barra gialla permette di continuare o annullare.`,
                label: "Revert",
                ok: `Revert di ${c.short} fatto`,
              },
            ),
        },
        "sep",
        {
          label: "Checkout…",
          onClick: () =>
            void act(
              { type: "checkout", target: c.hash, kind: "commit" },
              { confirm: "always", title: `Checkout di ${c.short}?`, detail: `I file della cartella diventano quelli del commit «${c.subject}» (detached HEAD: nessun branch attivo). Le modifiche non ancora in un commit restano, se non vanno in conflitto. Per tornare: Branches → checkout del tuo branch.`, label: "Checkout", ok: `Ora su ${c.short} (detached HEAD)` },
            ),
        },
      ],
    });

  const refsOf = (c: GitCommit) =>
    c.refs
      .split(",")
      .map((r) => r.trim())
      .filter(Boolean)
      .map((r) => r.replace(/^HEAD -> /, "● "));

  return (
    <div className="flex h-full min-h-0 flex-col text-xs">
      <div className="relative flex min-h-0 shrink-0 flex-col border-b border-zinc-200 dark:border-zinc-800" style={{ height: sel ? size : undefined, flex: sel ? undefined : "1 1 0%", maxHeight: sel ? "calc(100% - 4rem)" : undefined }}>
        {path && (
          <div className="flex items-center gap-1.5 border-b border-zinc-200 bg-sky-50 px-2 py-0.5 text-[11px] text-sky-800 dark:border-zinc-800 dark:bg-sky-950/40 dark:text-sky-300">
            <span className="min-w-0 flex-1 truncate">
              History di <span className="font-mono">{path}</span>
            </span>
            <button className="rounded p-0.5 hover:bg-sky-100 dark:hover:bg-sky-900" title="Torna a tutta la history" onClick={onClearPath}>
              <X className="size-3.5" />
            </button>
          </div>
        )}
        <div className="flex items-center gap-2 border-b border-zinc-200 px-2 py-0.5 text-[11px] text-zinc-500 dark:border-zinc-800">
          <span className="relative flex min-w-0 flex-1 items-center">
            <Search className="pointer-events-none absolute left-1.5 size-3 text-zinc-400" />
            <input className="field h-5 w-full py-0 pl-5 text-[11px]" placeholder="Cerca: messaggio, autore, hash, branch" value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Escape" && setQuery("")} />
          </span>
          <span className="shrink-0">{commits ? (needle ? `${shown?.length ?? 0} di ${commits.length}` : `${commits.length}${commits.length >= limit ? "+" : ""} commit`) : ""}</span>
          <MultiPick label="Branch" title="Solo i commit di questi branch (anche più di uno)" options={branchList} value={branches} onChange={setBranches} />
          <MultiPick label="Autori" title="Solo i commit di questi autori (anche più di uno)" options={peopleList} value={authors} onChange={setAuthors} />
          <label className={`flex shrink-0 items-center gap-1 ${branches.length ? "opacity-40" : ""}`} title={branches.length ? "Con dei branch scelti valgono quelli" : "Anche i commit degli altri branch (locali e remote)"}>
            <input type="checkbox" checked={all} disabled={branches.length > 0} onChange={(e) => setAll(e.target.checked)} /> All
          </label>
        </div>
        <div className="min-h-0 flex-1 overflow-auto">
          {error && <p className="p-2 whitespace-pre-wrap text-red-600 select-text">{error}</p>}
          {!commits && !error && (
            <p className="flex items-center gap-1.5 p-3 text-zinc-500">
              <Loader2 className="size-3.5 animate-spin" /> Carico la history…
            </p>
          )}
          {commits && !commits.length && <p className="p-3 text-zinc-500">Ancora nessun commit.</p>}
          {shown?.map((c) => (
            <div
              key={c.hash}
              className={`group flex h-6 shrink-0 cursor-default items-center gap-1.5 px-2 ${graph ? "pl-1" : ""} ${sel?.hash === c.hash ? "bg-sky-100 dark:bg-sky-900/50" : "hover:bg-zinc-50 dark:hover:bg-zinc-800/50"}`}
              onClick={() => setSel(c)}
              onContextMenu={(e) => (e.preventDefault(), commitMenu(c, e.clientX, e.clientY))}
              title={`${c.hash}\n${c.author} <${c.email}> · ${new Date(c.time * 1000).toLocaleString("it-IT")}${c.parents.length > 1 ? "\nMerge" : ""}\n\n${c.subject}`}
            >
              {graph && <GraphCell row={graph[index.get(c.hash)!]} head={/(^|, )HEAD( ->|$|,)/.test(c.refs)} merge={c.parents.length > 1} width={graphWidth} />}
              <span className="shrink-0 font-mono text-zinc-400">{c.short}</span>
              {refsOf(c).map((r) => {
                const lane = graph ? GRAPH_COLORS[graph[index.get(c.hash)!].color] : null;
                const plain = !r.startsWith("tag:") && !r.startsWith("● ");
                return (
                  <span
                    key={r}
                    className={`shrink-0 rounded px-1 text-[10px] ${r.startsWith("tag:") ? "bg-amber-500/15 text-amber-700 dark:text-amber-400" : r.startsWith("● ") ? "bg-sky-600 text-white" : lane ? "" : "bg-zinc-500/15 text-zinc-600 dark:text-zinc-300"}`}
                    style={plain && lane ? { background: `${lane}26`, color: lane } : undefined}
                  >
                    {r.replace(/^tag: /, "")}
                  </span>
                );
              })}
              {unpushed.has(c.hash) && (
                <span className="shrink-0 font-semibold text-sky-600" title="Commit non ancora inviato (push)">
                  ↑
                </span>
              )}
              <span className={`min-w-0 flex-1 truncate ${c.parents.length > 1 ? "text-zinc-500" : ""} ${unpushed.has(c.hash) ? "text-sky-700 dark:text-sky-300" : ""}`}>{c.subject}</span>
              <span className="shrink-0 truncate text-zinc-400 group-hover:hidden">
                {c.author.split(" ")[0]} · {when(c.time)}
              </span>
              <button className="hidden rounded p-0.5 group-hover:block hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Azioni" onClick={(e) => (e.stopPropagation(), commitMenu(c, e.clientX, e.clientY))}>
                <MoreHorizontal className="size-3.5" />
              </button>
            </div>
          ))}
          {commits && commits.length >= limit && limit < 2000 && !needle && (
            <button className="w-full py-1 text-center text-[11px] text-sky-600 hover:underline" onClick={() => setLimit((l) => Math.min(2000, l + 200))}>
              Carica altri 200 commit
            </button>
          )}
          {commits && needle && commits.length >= limit && <p className="px-2 py-1 text-[11px] text-zinc-400">La ricerca guarda i {commits.length} commit caricati: togli il filtro e usa «Carica altri» per andare più indietro.</p>}
        </div>
        {sel && handle}
      </div>
      {sel && (
        <div className="flex min-h-0 flex-1 flex-col">
          {file ? (
            <>
              <div className="flex items-center gap-2 border-b border-zinc-200 px-2 py-0.5 text-[11px] text-zinc-500 dark:border-zinc-800">
                <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Torna ai file del commit" onClick={() => setFile(null)}>
                  <ArrowLeft className="size-3.5" />
                </button>
                <span className="min-w-0 flex-1 truncate font-mono">{file.path}</span>
                <span className="shrink-0">{sel.short}</span>
              </div>
              <div className="min-h-0 flex-1">
                {(() => {
                  const i = files?.findIndex((f) => f.path === file.path) ?? -1;
                  const prev = i > 0 ? files![i - 1] : undefined;
                  const next = i >= 0 && files && i < files.length - 1 ? files[i + 1] : undefined;
                  return (
                    <GitFileDiff
                      repo={repo}
                      spec={{ path: file.path, beforePath: file.orig ?? undefined, before: file.status === "A" || !sel.parents[0] ? undefined : sel.parents[0], after: file.status === "D" ? undefined : sel.hash }}
                      nav={i < 0 ? undefined : { pos: `${i + 1}/${files!.length}`, enter, prev: prev && (() => showFile(prev, -1)), next: next && (() => showFile(next, 1)) }}
                    />
                  );
                })()}
              </div>
            </>
          ) : (
            <div className="min-h-0 flex-1 overflow-auto">
              <div className="border-b border-zinc-200 px-2 py-1 dark:border-zinc-800">
                <div className="flex items-start gap-1">
                  <div className="min-w-0 flex-1 font-medium select-text">{sel.subject}</div>
                  <AiButton conn={conn} title="Spiega questo commit con l'Assistente" onPanel={() => explain(sel)} className="inline-flex shrink-0 items-center gap-1 rounded px-1 text-[11px] text-violet-600 hover:bg-violet-100 disabled:opacity-40 dark:text-violet-400 dark:hover:bg-violet-900/40">
                    Spiega
                  </AiButton>
                </div>
                {body && body.includes("\n") && <div className="mt-0.5 max-h-40 overflow-auto text-[11px] whitespace-pre-wrap text-zinc-600 select-text dark:text-zinc-300">{body.split("\n").slice(1).join("\n").trim()}</div>}
                <div className="mt-0.5 text-[11px] text-zinc-500 select-text">
                  <span className="font-mono">{sel.short}</span> · {sel.author} &lt;{sel.email}&gt; · {new Date(sel.time * 1000).toLocaleString("it-IT")}
                  {unpushed.has(sel.hash) && <span className="text-sky-600"> · non ancora inviato</span>}
                  {sel.parents.length > 1 && " · merge: diff rispetto al primo parent"}
                  {!sel.parents.length && " · initial commit"}
                </div>
                {sel.parents.length > 0 && (
                  <div className="text-[11px] text-zinc-500">
                    {sel.parents.length > 1 ? "Parents: " : "Parent: "}
                    {sel.parents.map((p) => {
                      const pc = commits?.find((c) => c.hash === p);
                      return pc ? (
                        <button key={p} className="mr-1.5 font-mono text-sky-600 hover:underline" title={pc.subject} onClick={() => setSel(pc)}>
                          {pc.short}
                        </button>
                      ) : (
                        <span key={p} className="mr-1.5 font-mono" title="Non tra i commit caricati">
                          {p.slice(0, 7)}
                        </span>
                      );
                    })}
                  </div>
                )}
              </div>
              {!files && (
                <p className="flex items-center gap-1.5 p-3 text-zinc-500">
                  <Loader2 className="size-3.5 animate-spin" /> Carico i file…
                </p>
              )}
              {files?.map((f) => (
                <div key={f.path} className="flex h-6 cursor-default items-center gap-1.5 px-2 hover:bg-zinc-50 dark:hover:bg-zinc-800/50" onClick={() => showFile(f)} title={f.orig ? `${f.orig} → ${f.path}` : f.path}>
                  <span className={`w-3 shrink-0 text-center font-mono font-bold ${COLOR[f.status] ?? "text-zinc-500"}`}>{f.status}</span>
                  <span className={`truncate ${COLOR[f.status] ?? ""} ${f.status === "D" ? "line-through opacity-70" : ""}`}>{f.path.split("/").pop()}</span>
                  <span className="min-w-0 flex-1 truncate text-zinc-400">{f.orig ? `← ${f.orig}` : f.path.includes("/") ? f.path.slice(0, f.path.lastIndexOf("/")) : ""}</span>
                </div>
              ))}
              {files && !files.length && <p className="p-3 text-zinc-500">Nessun file cambiato.</p>}
            </div>
          )}
        </div>
      )}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  );
}
