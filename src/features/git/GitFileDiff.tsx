/**
 * Diff of a file between two versions (commit, index, working tree) or its blame, in the Git panel.
 * The diff view is customizable and remembered: unified or side by side, only the changed lines
 * (unchanged ones collapsed), line wrap, larger in a window over the app.
 */
import type { Extension } from "@codemirror/state";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import CodeMirror from "@uiw/react-codemirror";
import { ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Columns2, FileText, FoldVertical, Loader2, Maximize2, Minimize2, Rows2, UserSearch, Undo2, WrapText } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { toAppError } from "../../lib/api";
import { confirmProd } from "../../lib/prodConfirm";
import { notify } from "../../lib/notify";
import { useTheme } from "../../lib/theme";
import { SideBySide, chunkCount, compareTheme, goToChunk, stepChunk, unifiedCompare, type SideBySideApi } from "../files/Compare";
import { fsApi } from "../files/fsApi";
import { detectType, fileType } from "../files/fileTypes";
import { gitApi, type BlameLine, type GitRepoRef, type GitText } from "./gitApi";

export interface DiffSpec {
  path: string;
  /** Name in the "before" version (renames). */
  beforePath?: string;
  /** Commit, "" = index, null = working tree; undefined = nothing (new file). */
  before: string | null | undefined;
  after: string | null | undefined;
}

interface DiffPrefs {
  view: "unified" | "split";
  collapse: boolean;
  wrap: boolean;
  /** Blame of the cursor's line under the bar. */
  blame?: boolean;
}
const PREFS_KEY = "git:diff";
function loadPrefs(): DiffPrefs {
  try {
    return { view: "unified", collapse: true, wrap: true, ...JSON.parse(localStorage.getItem(PREFS_KEY) ?? "{}") };
  } catch {
    return { view: "unified", collapse: true, wrap: true };
  }
}
/** Same choice in every diff of the panel (Changes, History), kept on this Mac. */
function usePrefs() {
  const [p, setP] = useState(loadPrefs);
  useEffect(() => {
    const on = () => setP(loadPrefs());
    window.addEventListener("connector:git-diff-prefs", on);
    return () => window.removeEventListener("connector:git-diff-prefs", on);
  }, []);
  const set = (patch: Partial<DiffPrefs>) => {
    const next = { ...p, ...patch };
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify(next));
    } catch {
      /* not persisted */
    }
    setP(next);
    window.dispatchEvent(new Event("connector:git-diff-prefs"));
  };
  return [p, set] as const;
}

/** A diff of the working tree: each block can be reverted (the file is saved at once). */
export interface DiffRevert {
  fsId: string;
  /** Absolute path of the file. */
  path: string;
  production: boolean;
  /** Name of the server, for the production confirmation. */
  target: string;
  /** After a save: the status is read again. */
  onSaved: () => void;
  /** «Annulla tutte»: discard changes of the file (with its confirmation). */
  onRevertAll?: () => void;
}

/** Previous/next file of the list (Changes, files of a commit): the arrows go on from one file to the next. */
export interface DiffNav {
  prev?: () => void;
  next?: () => void;
  /** «4/10». */
  pos: string;
  /** Reached with the arrows: cursor on the first (1) or last (-1) change. */
  enter?: 1 | -1;
}

const fmt = (t: number) => new Date(t * 1000).toLocaleDateString("it-IT", { day: "2-digit", month: "2-digit", year: "2-digit" });
const NO_SETUP = { autocompletion: false, highlightActiveLine: false, foldGutter: false } as const;

export function GitFileDiff({
  repo,
  spec,
  revert,
  openAt,
  blameLine,
  nav,
}: {
  repo: GitRepoRef;
  spec: DiffSpec;
  revert?: DiffRevert;
  /** «Apri nell'editor alla riga» of the cursor (lines of the new version). */
  openAt?: (line: number) => void;
  /** The new version is the working tree: the blame of the cursor's line can be shown. */
  blameLine?: boolean;
  nav?: DiffNav;
}) {
  const [texts, setTexts] = useState<[GitText, GitText] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [prefs, setPrefs] = usePrefs();
  const [big, setBig] = useState(false);
  const { resolved } = useTheme();
  const [lang, setLang] = useState<Extension>([]);
  const [chunks, setChunks] = useState(0);
  const [line, setLine] = useState(1);
  const [blame, setBlame] = useState<BlameLine[] | string | null>(null);
  const [blameN, setBlameN] = useState(0);
  const showBlame = !!blameLine && !!prefs.blame;
  useEffect(() => {
    setBlame(null);
    if (!showBlame) return;
    let alive = true;
    gitApi.blame(repo, spec.path).then(
      (b) => alive && setBlame(b),
      (e) => alive && setBlame(toAppError(e).message),
    );
    return () => {
      alive = false;
    };
  }, [showBlame, repo.connId, repo.top, repo.trusted, spec.path, blameN]); // eslint-disable-line react-hooks/exhaustive-deps
  const view = useRef<EditorView | null>(null);
  const side = useRef<SideBySideApi>(null);
  /** The text on disk, as last saved (for the version kept in the local history). */
  const saved = useRef("");
  /** A text put back by the app (cancelled revert): not saved again. */
  const restoring = useRef(false);
  const prodOk = useRef(false);

  useEffect(() => {
    let alive = true;
    setTexts(null);
    setError(null);
    setChunks(0);
    view.current = null;
    const none: GitText = { text: "", binary: false, tooBig: false, missing: true };
    const load = (rev: string | null | undefined, path: string) => (rev === undefined ? Promise.resolve(none) : gitApi.text(repo, rev, path));
    Promise.all([load(spec.before, spec.beforePath ?? spec.path), load(spec.after, spec.path)])
      .then((t) => {
        if (!alive) return;
        saved.current = t[1].text;
        prodOk.current = false;
        setTexts(t);
      })
      .catch((e) => alive && setError(toAppError(e).message));
    return () => {
      alive = false;
    };
  }, [repo.connId, repo.top, repo.trusted, spec.path, spec.beforePath, spec.before, spec.after]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    let alive = true;
    const first = texts?.[1].text.split("\n", 1)[0] ?? "";
    void fileType(detectType(spec.path.split("/").pop() ?? spec.path, first))
      .load()
      .then((e) => alive && setLang(e), () => {});
    return () => {
      alive = false;
    };
  }, [spec.path, !!texts]); // eslint-disable-line react-hooks/exhaustive-deps

  const before = texts?.[0].text ?? "";
  const common = useMemo(() => [lang, ...(prefs.wrap ? [EditorView.lineWrapping] : []), EditorState.readOnly.of(true), EditorView.editable.of(false)], [lang, prefs.wrap]);
  // A block reverted: the file is written at once (the previous text goes to the local history).
  const onText = async (text: string) => {
    if (restoring.current || !revert || text === saved.current) return;
    const back = () => {
      restoring.current = true;
      if (prefs.view === "split") side.current?.setText(saved.current);
      else view.current?.dispatch({ changes: { from: 0, to: view.current.state.doc.length, insert: saved.current } });
      restoring.current = false;
    };
    if (revert.production && !prodOk.current) {
      const ok = await confirmProd({ action: "Annullare la modifica", target: revert.target, detail: `${revert.path}\n\nIl file viene salvato subito sul server; la versione di prima resta nella cronologia locale del file.`, button: "Annulla la modifica" });
      if (!ok) return back();
      prodOk.current = true;
    }
    try {
      await fsApi.writeText(revert.fsId, revert.path, text, saved.current);
      saved.current = text;
      revert.onSaved();
      setBlameN((n) => n + 1);
    } catch (e) {
      notify(`Salvataggio non riuscito: ${toAppError(e).message}`, "err");
      back();
    }
  };
  const onTextRef = useRef(onText);
  onTextRef.current = onText;
  const editable = !!revert;
  const unified = useMemo(
    () => [
      ...common,
      unifiedCompare(before, prefs.collapse, editable),
      compareTheme,
      EditorView.updateListener.of((u) => {
        if (u.docChanged || u.startState.doc.length === 0) setChunks(chunkCount(u.state));
        if (u.docChanged) void onTextRef.current(u.state.doc.toString());
        if (u.selectionSet || u.docChanged) setLine(u.state.doc.lineAt(u.state.selection.main.head).number);
      }),
    ],
    [common, before, prefs.collapse, editable],
  );
  /** The first/last change once, when the file was reached with the arrows (not at each re-creation of the editor). */
  const entered = useRef<string | null>(null);
  const specKey = `${spec.path}|${spec.before}|${spec.after}`;
  const start = (): "first" | "last" | undefined => {
    if (!nav?.enter || entered.current === specKey) return undefined;
    entered.current = specKey;
    return nav.enter > 0 ? "first" : "last";
  };
  const move = (dir: 1 | -1) => {
    const moved = chunks > 0 && (prefs.view === "split" ? !!side.current?.step(dir) : !!view.current && stepChunk(view.current, dir));
    if (moved) return;
    const other = dir > 0 ? nav?.next : nav?.prev;
    if (other) return other();
    // Last (first) file of the list: round within the file, as before.
    if (chunks > 0) {
      if (prefs.view === "split") (dir > 0 ? side.current?.next() : side.current?.prev());
      else if (view.current) goToChunk(view.current, dir > 0 ? "first" : "last");
    }
  };

  const toggle = (on: boolean, title: string, Icon: typeof Rows2, onClick: () => void, label?: string) => (
    <button className={`flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 whitespace-nowrap ${on ? "bg-zinc-200 text-zinc-900 dark:bg-zinc-700 dark:text-zinc-100" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`} title={title} onClick={onClick}>
      <Icon className="size-3.5 shrink-0" />
      {/* In a narrow panel only the icon (the title says what it is). */}
      {label && <span className="hidden @2xl:inline">{label}</span>}
    </button>
  );
  const bar = (
    // @container: in a narrow panel the buttons lose their labels and the counters get shorter, nothing wraps.
    <div className="@container flex shrink-0 items-center gap-0.5 overflow-hidden border-b border-zinc-200 px-2 py-0.5 text-[11px] whitespace-nowrap text-zinc-500 dark:border-zinc-800">
      {toggle(prefs.view === "unified", "Unified: righe tolte e aggiunte una sotto l'altra", Rows2, () => setPrefs({ view: "unified" }), "Unified")}
      {toggle(prefs.view === "split", "Side by side: versione precedente a sinistra, nuova a destra", Columns2, () => setPrefs({ view: "split" }), "Side by side")}
      <span className="mx-1 h-3 w-px shrink-0 bg-zinc-300 dark:bg-zinc-700" />
      {toggle(prefs.collapse, "Solo le righe cambiate (le altre raccolte in «N righe uguali»)", FoldVertical, () => setPrefs({ collapse: !prefs.collapse }))}
      {toggle(prefs.wrap, "Manda a capo le righe lunghe", WrapText, () => setPrefs({ wrap: !prefs.wrap }))}
      {nav && (
        <>
          <span className="mx-1 h-3 w-px shrink-0 bg-zinc-300 dark:bg-zinc-700" />
          <button className="shrink-0 rounded px-1 py-0.5 hover:bg-zinc-200 disabled:opacity-30 disabled:hover:bg-transparent dark:hover:bg-zinc-800" title="File precedente" disabled={!nav.prev} onClick={nav.prev}>
            <ChevronLeft className="size-3.5" />
          </button>
          <span className="shrink-0 tabular-nums" title={`File ${nav.pos} dell'elenco`}>
            <span className="hidden @2xl:inline">file </span>
            {nav.pos}
          </span>
          <button className="shrink-0 rounded px-1 py-0.5 hover:bg-zinc-200 disabled:opacity-30 disabled:hover:bg-transparent dark:hover:bg-zinc-800" title="File successivo" disabled={!nav.next} onClick={nav.next}>
            <ChevronRight className="size-3.5" />
          </button>
        </>
      )}
      {texts && (chunks > 0 || nav) && (
        <>
          <span className="mx-1 h-3 w-px shrink-0 bg-zinc-300 dark:bg-zinc-700" />
          {toggle(false, nav ? "Modifica precedente (dalla prima: il file precedente)" : "Modifica precedente", ChevronUp, () => move(-1))}
          {toggle(false, nav ? "Modifica successiva (dall'ultima: il file successivo)" : "Modifica successiva", ChevronDown, () => move(1))}
          <span className="shrink-0 px-1 tabular-nums" title={chunks === 0 ? "Nessuna modifica nel testo" : chunks === 1 ? "1 modifica" : `${chunks} modifiche`}>
            {chunks}
            <span className="hidden @2xl:inline">{chunks === 0 ? " modifiche nel testo" : chunks === 1 ? " modifica" : " modifiche"}</span>
          </span>
          {chunks > 0 && revert?.onRevertAll && toggle(false, "Annulla tutte le modifiche del file (discard changes)", Undo2, revert.onRevertAll, "Annulla tutte")}
        </>
      )}
      <span className="min-w-0 flex-1" />
      {texts && openAt && toggle(false, `Apri il file nell'editor alla riga ${line} (quella del cursore)`, FileText, () => openAt(line), `Riga ${line}`)}
      {texts && blameLine && toggle(showBlame, "Blame della riga del cursore: commit, autore e data", UserSearch, () => setPrefs({ blame: !prefs.blame }))}
      {big && <span className="min-w-0 truncate font-mono">{spec.path}</span>}
      {toggle(big, big ? "Torna nel pannello (Esc)" : "Ingrandisci il diff", big ? Minimize2 : Maximize2, () => setBig(!big))}
    </div>
  );

  let body;
  if (error) body = <p className="p-3 text-xs whitespace-pre-wrap text-red-600 select-text">{error}</p>;
  else if (!texts)
    body = (
      <p className="flex items-center gap-1.5 p-3 text-xs text-zinc-500">
        <Loader2 className="size-3.5 animate-spin" /> Carico il diff…
      </p>
    );
  else {
    const [a, b] = texts;
    if (a.binary || b.binary) body = <p className="p-3 text-xs text-zinc-500">File binario: nessun diff da mostrare.</p>;
    else if (a.tooBig || b.tooBig) body = <p className="p-3 text-xs text-zinc-500">File oltre 1 MB: diff non mostrato.</p>;
    else if (a.text === b.text) body = <p className="p-3 text-xs text-zinc-500">{a.missing && b.missing ? "Il file non c'è in nessuna delle due versioni." : "Contenuto identico (cambiano solo permessi o fine riga)."}</p>;
    else if (prefs.view === "split")
      body = <SideBySide ref={side} key={`${spec.path}|${spec.before}|${spec.after}|${prefs.collapse}`} original={a.text} value={b.text} onChange={(t) => void onText(t)} onChunks={setChunks} onCursor={setLine} start={start} extensions={common} theme={resolved} basicSetup={NO_SETUP} collapse={prefs.collapse} editable={false} revert={editable} />;
    else body = <CodeMirror key={`${spec.path}|${spec.before}|${spec.after}|${prefs.collapse}`} value={b.text} theme={resolved} height="100%" className="h-full text-xs" extensions={unified} basicSetup={NO_SETUP} onCreateEditor={(v) => {
          view.current = v;
          setChunks(chunkCount(v.state));
          const at = start();
          if (at) setTimeout(() => view.current === v && goToChunk(v, at), 0);
        }} />;
  }

  useEffect(() => {
    if (!big) return;
    const key = (e: KeyboardEvent) => e.key === "Escape" && setBig(false);
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [big]);

  const bl = typeof blame === "object" && blame ? blame[line - 1] : undefined;
  const blameBar = showBlame && (
    <div className="flex shrink-0 items-center gap-1.5 truncate border-b border-zinc-200 bg-zinc-50 px-2 py-0.5 text-[11px] text-zinc-500 dark:border-zinc-800 dark:bg-zinc-900">
      <UserSearch className="size-3 shrink-0" />
      {typeof blame === "string" ? (
        <span className="truncate text-amber-700 dark:text-amber-400">{blame}</span>
      ) : !blame ? (
        <span>Blame in corso…</span>
      ) : !bl ? (
        <span>Riga {line}: nessun dato</span>
      ) : /^0+$/.test(bl.hash) ? (
        <span>Riga {line}: modifica non ancora nel commit</span>
      ) : (
        <span className="truncate select-text" title={`${bl.hash}\n${bl.author} · ${fmt(bl.time)}\n${bl.summary}`}>
          Riga {line}: <span className="font-mono">{bl.hash.slice(0, 7)}</span> · {bl.author} · {fmt(bl.time)} · <span className="text-zinc-700 dark:text-zinc-300">{bl.summary}</span>
        </span>
      )}
    </div>
  );
  const content = (
    <div className="flex h-full min-h-0 flex-col">
      {bar}
      {blameBar}
      <div className="flex min-h-0 flex-1 overflow-hidden">{body}</div>
    </div>
  );
  if (!big) return content;
  return (
    <>
      <p className="p-3 text-xs text-zinc-500">Diff ingrandito: Esc per tornare qui.</p>
      {createPortal(
        <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-6" onClick={() => setBig(false)}>
          <div className="anim-pop flex h-full w-full flex-col overflow-hidden rounded-lg border border-zinc-200 bg-white shadow-xl dark:border-zinc-800 dark:bg-zinc-950" onClick={(e) => e.stopPropagation()}>
            {content}
          </div>
        </div>,
        document.body,
      )}
    </>
  );
}

export function GitBlame({ repo, path }: { repo: GitRepoRef; path: string }) {
  const [lines, setLines] = useState<BlameLine[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    setLines(null);
    setError(null);
    gitApi
      .blame(repo, path)
      .then((l) => alive && setLines(l))
      .catch((e) => alive && setError(toAppError(e).message));
    return () => {
      alive = false;
    };
  }, [repo.connId, repo.top, repo.trusted, path]); // eslint-disable-line react-hooks/exhaustive-deps
  if (error) return <p className="p-3 text-xs whitespace-pre-wrap text-red-600 select-text">{error}</p>;
  if (!lines)
    return (
      <p className="flex items-center gap-1.5 p-3 text-xs text-zinc-500">
        <Loader2 className="size-3.5 animate-spin" /> Carico il blame…
      </p>
    );
  return (
    <div className="h-full overflow-auto font-mono text-[11px] select-text">
      <table className="border-collapse">
        <tbody>
          {lines.map((l, i) => {
            const first = i === 0 || lines[i - 1].hash !== l.hash;
            const fresh = /^0+$/.test(l.hash);
            return (
              <tr key={i} className={first && i ? "border-t border-zinc-200 dark:border-zinc-800" : ""}>
                <td className="max-w-56 truncate pr-2 align-top whitespace-nowrap text-zinc-500" title={first ? `${l.hash.slice(0, 9)} · ${l.author} · ${fmt(l.time)}\n${l.summary}` : undefined}>
                  {first ? (fresh ? "Not committed yet" : `${l.hash.slice(0, 7)} ${fmt(l.time)} ${l.author}`) : ""}
                </td>
                <td className="pr-2 text-right align-top text-zinc-400 tabular-nums">{i + 1}</td>
                <td className="align-top whitespace-pre">{l.text}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
