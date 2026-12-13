/**
 * «Note»: notes, to-dos and meeting minutes kept on this Mac. List on the left (search, kind,
 * tag, completed ones), the chosen note on the right: its fields and the Markdown text, edited
 * and previewed side by side (the tasks `- [ ]` are checked in the preview). Saved by itself
 * shortly after each change; new notes get their id here, so quick saves never make two.
 */
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { EditorView } from "@codemirror/view";
import type { Extension } from "@codemirror/state";
import CodeMirror from "@uiw/react-codemirror";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Bell, BellOff, CalendarClock, Check, ChevronDown, History, ListTodo, MessageSquareText, NotebookPen, PanelLeftClose, PanelLeftOpen, Pin, PinOff, Plus, Search, StickyNote, Tag, Trash2, Users, X } from "lucide-react";
import { usePaneSize } from "../../lib/colwidths";
import { useWidth } from "../../lib/useWidth";
import { confirmDialog } from "../../lib/dialog";
import { notify, notifyError } from "../../lib/notify";
import { useTheme } from "../../lib/theme";
import { ownsKeys, useActiveSide } from "../../lib/active";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { dropNote, knownNote, noteBase, noteChangedHere, notesApi, NOTES_EVENT, putNote, takeNotesRequest, useNotes, type NotesRequest } from "../../lib/notes";
import { versionsApi } from "../../lib/versions";
import { VersionsPanel } from "../versions/VersionsPanel";
import { emptyNote, filterNotes, findNoteByTitle, fromLocalInput, hiddenDone, KIND_LABEL, KIND_PLURAL, noteTitle, parseTags, snippet, tagCounts, taskCount, toggleTask, toLocalInput, whenLabel, wordStats, type NoteFilter, type NoteItem, type NoteKind } from "../../lib/noteText";
import { sublimeKeymap } from "../files/textTools";
import { EditorShortcuts } from "../files/EditorShortcuts";
import { markdownEditing } from "../../lib/mdEdit";
import { pasteIndent } from "../../lib/pasteIndent";
import { Markdown } from "../help/Markdown";
import { HelpButton } from "../help/HelpButton";
import { TagBar } from "./TagBar";
import { useScrollSync } from "../../lib/scrollSync";
import { openFreePrompts, openPrompt } from "../../lib/prompts";

export const KIND_ICON = { note: StickyNote, todo: ListTodo, meeting: Users, prompt: MessageSquareText } as const;
/** The kinds made and switched here; prompts are written in their project (lib/prompts.ts). */
const KINDS: NoteKind[] = ["note", "todo", "meeting"];
const SAVE_DELAY = 600;

type MdView = "edit" | "split" | "preview";
const load = (k: string, d: string) => {
  try {
    return localStorage.getItem(`connector:notes:${k}`) ?? d;
  } catch {
    return d;
  }
};
const store = (k: string, v: string) => {
  try {
    localStorage.setItem(`connector:notes:${k}`, v);
  } catch {
    /* storage not available */
  }
};

/** Narrower than this (Affianca, a small window) the list closes and opens over the note. */
const NARROW = 760;
/** A note area narrower than this has no room for «Affiancato»: only Modifica and Anteprima (a
 *  saved «Affiancato» shows Modifica, and comes back when there is room). */
const SPLIT_MIN = 640;

const seg = (on: boolean) => `px-2 py-0.5 text-xs ${on ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`;

export function NotesView() {
  const { notes, loaded, external } = useNotes();
  const list = usePaneSize("notesList", { def: 300, min: 200, max: 560 });
  const preview = usePaneSize("notesPreview", { def: 420, min: 220, max: 1000, edge: "start", reserve: 300 });
  const { resolved } = useTheme();
  const activeSide = useActiveSide();
  const root = useRef<HTMLDivElement>(null);
  const width = useWidth(root);
  const narrow = width > 0 && width < NARROW;
  /** Wide: the list hidden by its button (remembered). Narrow: the list shown over the note. */
  const [listHidden, setListHidden] = useState(() => load("listHidden", "0") === "1");
  const [peek, setPeek] = useState(false);
  useEffect(() => store("listHidden", listHidden ? "1" : "0"), [listHidden]);
  useEffect(() => {
    if (!narrow) setPeek(false);
  }, [narrow]);
  const searchRef = useRef<HTMLInputElement>(null);
  // Over the note: the keyboard in the list, so Esc closes it and typing searches.
  useEffect(() => {
    if (peek) searchRef.current?.focus();
  }, [peek]);

  const [filter, setFilter] = useState<NoteFilter>(() => ({ q: "", kind: (load("kind", "all") as NoteFilter["kind"]) || "all", tag: null, showDone: load("showDone", "0") === "1" }));
  const setF = (f: Partial<NoteFilter>) => setFilter((x) => ({ ...x, ...f }));
  useEffect(() => store("kind", filter.kind), [filter.kind]);
  useEffect(() => store("showDone", filter.showDone ? "1" : "0"), [filter.showDone]);
  const [mdView, setMdView] = useState<MdView>(() => {
    const v = load("mdView", "split");
    return v === "edit" || v === "preview" ? v : "split";
  });
  const [newMenu, setNewMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);

  // ---------- the open note and its saving ----------
  const [draft, setDraftState] = useState<NoteItem | null>(null);
  const draftRef = useRef<NoteItem | null>(null);
  // Words and characters of the selected text, for the strip above the text.
  const [sel, setSel] = useState<{ words: number; chars: number } | null>(null);
  const [tagText, setTagText] = useState("");
  const [peopleText, setPeopleText] = useState("");
  /** The open note was never saved (a new one nobody typed in yet: not in the list). */
  const [fresh, setFresh] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const chain = useRef<Promise<unknown>>(Promise.resolve());
  const dirty = useRef(false);
  const [versionsOpen, setVersionsOpen] = useState(() => load("versions", "0") === "1");
  useEffect(() => store("versions", versionsOpen ? "1" : "0"), [versionsOpen]);

  const flush = useCallback(() => {
    clearTimeout(timer.current);
    timer.current = undefined;
    const n = draftRef.current;
    if (!n || !dirty.current) return;
    dirty.current = false;
    setFresh(false);
    const snap = { ...n };
    chain.current = chain.current.then(() =>
      notesApi.save({ ...snap, updatedAt: noteBase.get(snap.id) ?? snap.updatedAt }).then(
        (saved) => {
          noteBase.set(saved.id, saved.updatedAt);
          if (saved.conflict) notify(`«${noteTitle(saved)}» era cambiata altrove (un'altra finestra o l'Assistente): vale quello che hai scritto qui, l'altro testo è nelle Versioni`, "warn");
          putNote({ ...saved, conflict: undefined });
          // Fields the backend decides (dates, reminder sent), not what was typed meanwhile.
          const cur = draftRef.current;
          if (cur?.id === saved.id) {
            const next = { ...cur, createdAt: saved.createdAt, updatedAt: saved.updatedAt, reminded: saved.reminded, remindAt: dirty.current ? cur.remindAt : saved.remindAt };
            draftRef.current = next;
            setDraftState(next);
          }
        },
        (e) => notifyError(e, "Nota non salvata"),
      ),
    );
  }, []);

  /** A change of the open note: shown at once, saved shortly after (at once with `now`). */
  const edit = useCallback(
    (patch: Partial<NoteItem>, now = false) => {
      const cur = draftRef.current;
      if (!cur) return;
      const next = { ...cur, ...patch };
      draftRef.current = next;
      setDraftState(next);
      dirty.current = true;
      clearTimeout(timer.current);
      if (now) flush();
      else timer.current = setTimeout(flush, SAVE_DELAY);
    },
    [flush],
  );

  const open = useCallback(
    (n: NoteItem | null, isNew = false) => {
      // Never in this editor: in the «Prompt» of its project.
      if (n?.kind === "prompt") return openPrompt(n);
      flush();
      if (n) knownNote(n);
      draftRef.current = n;
      setDraftState(n);
      setFresh(isNew);
      setTagText(n?.tags.join(", ") ?? "");
      setSel(null);
      setPeopleText(n?.attendees.join(", ") ?? "");
    },
    [flush],
  );

  const create = useCallback(
    (asked: NoteKind, title = "") => {
      // A prompt is written in the «Prompt» page (or in its project), never here.
      if (asked === "prompt") return openFreePrompts({ fresh: true });
      const kind = asked;
      const n = { ...emptyNote(kind), id: crypto.randomUUID(), title, tags: filter.tag ? [filter.tag] : [] };
      if (kind === "meeting") n.meetingAt = toLocalInput(new Date().toISOString());
      open(n, true);
      if (filter.kind !== "all" && filter.kind !== kind) setF({ kind });
      setTimeout(() => root.current?.querySelector<HTMLElement>(title ? ".cm-content" : "[data-note-title]")?.focus(), 30);
    },
    [open, filter.kind, filter.tag],
  );

  // Saved before leaving (view closed, app reloaded).
  useEffect(() => {
    window.addEventListener("beforeunload", flush);
    return () => {
      window.removeEventListener("beforeunload", flush);
      flush();
    };
  }, [flush]);

  // Changed elsewhere (the Assistente, a reminder): the open note follows, unless being edited.
  useEffect(() => {
    if (!external.n) return;
    const cur = draftRef.current;
    if (!cur || cur.id !== external.id || dirty.current) return;
    const n = notes.find((x) => x.id === cur.id);
    if (n) open(n);
  }, [external]); // eslint-disable-line react-hooks/exhaustive-deps

  // Opened from ⌘K, a reminder or the Assistente: on a note, or on a new one.
  const wanted = useRef<NotesRequest | null | undefined>(undefined);
  if (wanted.current === undefined) wanted.current = takeNotesRequest();
  const [asked, setAsked] = useState(0);
  useEffect(() => {
    const on = () => {
      wanted.current = takeNotesRequest();
      setAsked((n) => n + 1);
    };
    window.addEventListener(NOTES_EVENT, on);
    return () => window.removeEventListener(NOTES_EVENT, on);
  }, []);
  useEffect(() => {
    if (!loaded) return;
    const r = wanted.current;
    wanted.current = null;
    if (r?.create) return create(r.create);
    if (r?.select) {
      const n = notes.find((x) => x.id === r.select);
      if (n) {
        if (n.done && !filter.showDone) setF({ showDone: true });
        if (filter.kind !== "all" && filter.kind !== n.kind) setF({ kind: "all" });
        return open(n);
      }
    }
    // Nothing chosen yet, or the open note was deleted: the first one shown.
    const cur = draftRef.current;
    if (!cur || (!fresh && !notes.some((x) => x.id === cur.id))) {
      const first = filterNotes(notes, filter).find((n) => n.kind !== "prompt");
      if (first ?? cur) open(first ?? null);
    }
  }, [loaded, notes, asked]); // eslint-disable-line react-hooks/exhaustive-deps

  // ⌘N: a new note (of the kind shown), when this view takes the keys.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.shiftKey || e.altKey || e.key.toLowerCase() !== "n") return;
      if (!ownsKeys(root.current, activeSide)) return;
      e.preventDefault();
      create(filter.kind === "all" ? "note" : filter.kind);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [activeSide, create, filter.kind]);

  // ---------- list ----------
  const shown = useMemo(() => {
    const out = filterNotes(notes, filter);
    // The open note stays visible while it is edited (a to-do just completed, a title changed).
    if (draft && !fresh && !out.some((n) => n.id === draft.id)) {
      const n = notes.find((x) => x.id === draft.id);
      if (n && (filter.kind === "all" || n.kind === filter.kind)) out.push(n);
    }
    return out;
  }, [notes, filter, draft, fresh]);
  const hidden = useMemo(() => hiddenDone(notes, filter), [notes, filter]);
  const tags = useMemo(() => tagCounts(notes), [notes]);
  const counts = useMemo(() => {
    const c: Record<string, number> = { all: 0, note: 0, todo: 0, meeting: 0, prompt: 0 };
    for (const n of notes)
      if (!n.done && n.kind !== "prompt") {
        c.all++;
        c[n.kind]++;
      }
    return c;
  }, [notes]);

  /** Done / not done from the list (the open note through its draft). */
  const toggleDone = (n: NoteItem) => {
    if (draftRef.current?.id === n.id) return edit({ done: !n.done }, true);
    void notesApi.save({ ...n, done: !n.done }).then((s) => {
      noteBase.set(s.id, s.updatedAt);
      putNote({ ...s, conflict: undefined });
      if (s.done && !filter.showDone) notify(`«${noteTitle(s)}» segnata come fatta: la ritrovi in Completate`);
    }, (e) => notifyError(e, "Nota non salvata"));
  };

  const remove = async () => {
    const n = draftRef.current;
    if (!n) return;
    if (fresh) return open(null);
    const ok = await confirmDialog({ title: `Eliminare «${noteTitle(n)}»?`, body: "La nota va in «Eliminate di recente», in fondo all'elenco: per 30 giorni la puoi ripristinare.", confirmLabel: "Elimina", danger: true });
    if (!ok) return;
    clearTimeout(timer.current);
    dirty.current = false;
    try {
      await chain.current;
      await notesApi.remove(n.id);
      const next = shown.filter((x) => x.id !== n.id);
      const i = shown.findIndex((x) => x.id === n.id);
      dropNote(n.id);
      open(next[Math.min(Math.max(i, 0), next.length - 1)] ?? null);
    } catch (e) {
      notifyError(e, "Nota non eliminata");
    }
  };

  /** «Ripristina» in the Versions: what is typed is saved first, then the version replaces it. */
  const restoreVersion = async (versionId: number) => {
    flush();
    await chain.current;
    const n = await versionsApi.restoreNote(versionId);
    noteBase.set(n.id, n.updatedAt);
    dirty.current = false;
    noteChangedHere(n);
    open(n);
    return n;
  };

  /** «Eliminate di recente»: the notes deleted in the last 30 days, one click to bring one back. */
  const trashMenu = async (e: React.MouseEvent) => {
    const at = { x: e.clientX, y: e.clientY };
    try {
      const t = await versionsApi.trash("note");
      const items: MenuItem[] = [{ header: "Eliminate negli ultimi 30 giorni: clic per ripristinare" }];
      if (!t.length) items.push({ label: "Nessuna nota eliminata", disabled: true });
      for (const v of t)
        items.push({
          key: String(v.id),
          label: `${v.title || "Senza titolo"} · ${whenLabel(new Date(v.ts).toISOString())}`,
          onClick: () =>
            void restoreVersion(v.id).then(
              (n) => {
                if (n.done && !filter.showDone) setF({ showDone: true });
                notify(`«${noteTitle(n)}» ripristinata`);
              },
              (err) => notifyError(err, "Nota non ripristinata"),
            ),
        });
      if (t.length)
        items.push("sep", {
          label: "Svuota: elimina definitivamente…",
          onClick: async () => {
            if (!(await confirmDialog({ title: `Eliminare definitivamente ${t.length === 1 ? "1 nota" : `${t.length} note`}?`, body: "Le note eliminate e le loro versioni vengono cancellate da questo Mac.", confirmLabel: "Elimina", danger: true }))) return;
            await versionsApi.remove("note", { trash: true }).then(() => notify("Note eliminate cancellate"), (err) => notifyError(err, "Non cancellate"));
          },
        });
      setNewMenu({ ...at, items });
    } catch (err) {
      notifyError(err, "Note eliminate non lette");
    }
  };

  const newChoices = (e: React.MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    setNewMenu({
      x: r.left,
      y: r.bottom + 4,
      items: KINDS.map((k) => {
        const Icon = KIND_ICON[k];
        return {
          label: (
            <span className="flex items-center gap-2">
              <Icon className="size-3.5" /> {k === "note" ? "Nota" : k === "todo" ? "Cose da fare" : "Riunione"}
            </span>
          ),
          onClick: () => create(k),
        };
      }),
    });
  };

  // ---------- editor ----------
  const [lang, setLang] = useState<Extension>([]);
  useEffect(() => {
    void import("@codemirror/lang-markdown").then((m) => setLang(m.markdown()));
  }, []);
  // `[[` suggests the titles of the other notes (read when typed: the extension stays the same).
  const titles = useRef<() => string[]>(() => []);
  titles.current = () => notes.filter((n) => n.id !== draftRef.current?.id).map(noteTitle);
  const extensions = useMemo(
    () => [
      lang,
      sublimeKeymap,
      markdownEditing(() => titles.current()),
      pasteIndent(),
      EditorView.lineWrapping,
      EditorView.updateListener.of((u) => {
        if (!u.selectionSet && !u.docChanged) return;
        const text = u.state.selection.ranges.map((r) => u.state.sliceDoc(r.from, r.to)).join("\n");
        const st = text.trim() ? wordStats(text) : null;
        setSel((p) => (p?.words === st?.words && p?.chars === st?.chars ? p : st && { words: st.words, chars: st.chars }));
      }),
    ],
    [lang],
  );
  const setup = useMemo(() => ({ autocompletion: false, lineNumbers: false, foldGutter: false, highlightActiveLine: false, crosshairCursor: true }), []);
  const onBody = useCallback((body: string) => edit({ body }), [edit]);
  const mdCtx = useMemo(
    () => ({
      image: (src: string) => (/^https:\/\//.test(src) ? src : undefined),
      link: (href: string) => void (/^https?:/.test(href) && openUrl(href).catch(notifyError)),
      task: (n: number, done: boolean) => {
        const cur = draftRef.current;
        if (cur) edit({ body: toggleTask(cur.body, n, done) }, true);
      },
      // [[nome]]: the note with that title (a done one too), else a new note with it.
      wiki: (name: string) => {
        const n = findNoteByTitle(notes, name);
        return {
          exists: !!n,
          open: () => {
            if (!n) return create("note", name);
            if (n.done && !filter.showDone) setF({ showDone: true });
            if (filter.kind !== "all" && filter.kind !== n.kind) setF({ kind: "all" });
            open(n);
          },
        };
      },
    }),
    [edit, notes, create, open, filter.showDone, filter.kind], // eslint-disable-line react-hooks/exhaustive-deps
  );
  const setView = (v: MdView) => (setMdView(v), store("mdView", v));

  const tasks = draft ? taskCount(draft.body) : { open: 0, all: 0 };
  const stats = useMemo(() => wordStats(draft?.body ?? ""), [draft?.body]);
  // Narrow with no note open: the list takes the whole width (an empty note area helps nobody).
  const listMode: "inline" | "full" | "over" | "none" = narrow ? (!draft ? "full" : peek ? "over" : "none") : listHidden ? "none" : "inline";
  const noteWidth = narrow ? width : width - (listMode === "inline" ? list.size : 0);
  const tooNarrow = width > 0 && noteWidth < SPLIT_MIN;
  const shownView: MdView = tooNarrow && mdView === "split" ? "edit" : mdView;
  // «Affiancato»: the editor and the preview scroll together.
  const [cmView, setCmView] = useState<EditorView | null>(null);
  const [previewEl, setPreviewEl] = useState<HTMLDivElement | null>(null);
  useScrollSync(cmView, previewEl, shownView === "split");
  const pick = (n: NoteItem) => {
    open(n);
    setPeek(false);
  };
  const showList = () => (narrow ? setPeek(true) : setListHidden(false));
  const hideList = () => (narrow ? setPeek(false) : setListHidden(true));
  return (
    <div ref={root} className="flex h-full flex-col">
      <header className="bar flex flex-wrap items-center gap-2 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <h1 className="flex items-center gap-2 font-semibold">
          <NotebookPen className="size-4 text-sky-600" /> Note
        </h1>
        <span className="text-xs text-zinc-500">{counts.all === 1 ? "1 aperta" : `${counts.all} aperte`}</span>
        <div className="flex-1" />
        <div className="flex">
          <button className="btn btn-primary rounded-r-none" title="Nuova nota del tipo mostrato (⌘N)" onClick={() => create(filter.kind === "all" ? "note" : filter.kind)}>
            <Plus className="size-4" /> {filter.kind === "todo" ? "Nuove cose da fare" : filter.kind === "meeting" ? "Nuova riunione" : "Nuova nota"}
          </button>
          <button className="btn btn-primary rounded-l-none border-l-0 px-1.5 shadow-[inset_1px_0_0_rgb(255_255_255/0.35)]" title="Nota, cose da fare o riunione" onClick={newChoices}>
            <ChevronDown className="size-4" />
          </button>
        </div>
        <HelpButton topic="note" />
      </header>
      <div className="relative flex min-h-0 flex-1">
        {listMode === "over" && <div className="absolute inset-0 z-10 bg-black/20" onClick={() => setPeek(false)} />}
        {/* ---------- list ---------- */}
        <div
          className={`flex-col border-r border-zinc-200 dark:border-zinc-800 ${listMode === "none" ? "hidden" : "flex"} ${listMode === "full" ? "min-w-0 flex-1" : "shrink-0"} ${listMode === "over" ? "absolute inset-y-0 left-0 z-20 bg-white shadow-xl dark:bg-zinc-950" : "relative"}`}
          style={listMode === "full" ? undefined : { width: listMode === "over" ? Math.min(list.size, width - 60) : list.size }}
          onKeyDown={(e) => e.key === "Escape" && listMode === "over" && setPeek(false)}
        >
          {listMode !== "full" && list.handle}
          <div className="flex flex-col gap-2 p-2">
            <div className="flex items-center gap-1">
              <div className="relative min-w-0 flex-1">
                <Search className="absolute top-2 left-2 size-3.5 text-zinc-400" />
                <input ref={searchRef} className="field pl-7" placeholder="Cerca titolo, testo, #etichetta…" value={filter.q} onChange={(e) => setF({ q: e.target.value })} />
              </div>
              {listMode !== "full" && (
                <button className="btn px-1.5" title={narrow ? "Chiudi l'elenco (Esc)" : "Nascondi l'elenco: più spazio per la nota"} onClick={hideList}>
                  <PanelLeftClose className="size-4" />
                </button>
              )}
            </div>
            <div className="flex overflow-hidden rounded border border-zinc-300 text-xs dark:border-zinc-700">
              {(["all", ...KINDS, ...(notes.some((n) => n.kind === "prompt") || filter.kind === "prompt" ? (["prompt"] as const) : [])] as const).map((k) => (
                <button key={k} className={`flex-1 ${seg(filter.kind === k)}`} onClick={() => setF({ kind: k })} title={counts[k] ? `${counts[k]} da completare` : undefined}>
                  {k === "all" ? "Tutte" : KIND_PLURAL[k]}
                </button>
              ))}
            </div>
            <TagBar
              tags={tags}
              selected={filter.tag}
              onPick={(tag) => setF({ tag })}
              right={
                <label className="flex shrink-0 items-center gap-1 text-zinc-500" title="Mostra anche le note segnate come fatte">
                  <input type="checkbox" checked={filter.showDone} onChange={(e) => setF({ showDone: e.target.checked })} /> Completate
                </label>
              }
            />
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
            {fresh && draft && <ListRow n={draft} selected onClick={() => {}} onDone={() => {}} />}
            {shown.map((n, i) => (
              <Fragment key={n.id}>
                {n.done && !shown[i - 1]?.done && <div className="mt-3 mb-1 px-2 text-[11px] font-semibold tracking-wide text-zinc-500 uppercase">Completate</div>}
                <ListRow n={draftRef.current?.id === n.id && draft ? { ...draft, doneAt: n.doneAt } : n} selected={draft?.id === n.id} onClick={() => pick(n)} onDone={() => toggleDone(n)} />
              </Fragment>
            ))}
            {hidden > 0 && (
              <button className="mt-2 w-full rounded-md px-2 py-1.5 text-left text-xs text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => setF({ showDone: true })} title="Le note segnate come fatte non si cancellano: sono qui">
                {hidden === 1 ? "1 completata" : `${hidden} completate`} · <span className="text-sky-600">mostra</span>
              </button>
            )}
            {loaded && !notes.length && !fresh && (
              <p className="p-3 text-sm text-zinc-500">
                Nessuna nota. Creane una con <b>Nuova nota</b> (⌘N): appunti, cose da fare, verbali di riunione. Puoi anche chiedere all'Assistente di prendere nota.
              </p>
            )}
            {!!notes.length && !shown.length && !fresh && <p className="p-3 text-sm text-zinc-500">Nessuna nota trovata.</p>}
            <button className="mt-2 flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-xs text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={(e) => void trashMenu(e)} title="Le note eliminate restano recuperabili per 30 giorni">
              <Trash2 className="size-3.5" /> Eliminate di recente
            </button>
          </div>
        </div>

        {/* ---------- the note ---------- */}
        <div className={`@container min-w-0 flex-1 flex-col ${listMode === "full" ? "hidden" : "flex"}`}>
          {draft ? (
            <>
              <div className="flex flex-col gap-2 border-b border-zinc-200 px-4 py-3 dark:border-zinc-800">
                <div className="bar flex flex-wrap items-center gap-2">
                  {listMode === "none" && (
                    <button className="btn px-1.5" title="Mostra l'elenco delle note" onClick={showList}>
                      <PanelLeftOpen className="size-4" />
                    </button>
                  )}
                  <input
                    data-note-title
                    className="min-w-40 flex-1 basis-full bg-transparent @2xl:basis-0 text-lg font-semibold outline-none placeholder:text-zinc-400"
                    placeholder={draft.body.trim() ? noteTitle({ title: "", body: draft.body }) : "Titolo"}
                    value={draft.title}
                    onChange={(e) => edit({ title: e.target.value })}
                    onKeyDown={(e) => {
                      if (e.key !== "Enter") return;
                      e.preventDefault();
                      root.current?.querySelector<HTMLElement>(".cm-content")?.focus();
                    }}
                  />
                  <div className="flex h-7 shrink-0 overflow-hidden rounded-md border border-zinc-300 dark:border-zinc-700">
                    {KINDS.map((k) => (
                      <button key={k} className={`${seg(draft.kind === k)} @lg:px-2.5`} onClick={() => edit({ kind: k }, true)}>
                        {KIND_LABEL[k]}
                      </button>
                    ))}
                  </div>
                  <button className={`btn px-1.5 ${draft.pinned ? "text-sky-600" : ""}`} title={draft.pinned ? "Togli dall'alto dell'elenco" : "Tieni in alto nell'elenco"} onClick={() => edit({ pinned: !draft.pinned }, true)}>
                    {draft.pinned ? <PinOff className="size-4" /> : <Pin className="size-4" />}
                  </button>
                  {/* Only a to-do gets done; a note or minutes marked done before can still be reopened. */}
                  {(draft.kind === "todo" || draft.done) && (
                    <button className={`btn ${draft.done ? "text-emerald-600" : ""}`} title={draft.done ? "Riapri: torna nell'elenco" : "Segna come fatta: esce dall'elenco (Completate per rivederla)"} onClick={() => edit({ done: !draft.done }, true)}>
                      <Check className="size-4" /> <span className="hidden @lg:inline">{draft.done ? (draft.kind === "todo" ? "Fatta" : "Riapri") : "Fatto"}</span>
                    </button>
                  )}
                  <button className={`btn px-1.5 ${versionsOpen ? "text-sky-600" : ""}`} title="Versioni: i testi precedenti di questa nota, da confrontare e ripristinare" onClick={() => setVersionsOpen((v) => !v)}>
                    <History className="size-4" />
                  </button>
                  <button className="btn btn-danger px-1.5" title="Elimina la nota" onClick={() => void remove()}>
                    <Trash2 className="size-4" />
                  </button>
                </div>
                <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
                  <label className="flex min-w-48 flex-1 items-center gap-1.5" title="Etichette, separate da virgole">
                    <Tag className="size-3.5 shrink-0 text-zinc-400" />
                    <input
                      className="min-w-0 flex-1 bg-transparent outline-none placeholder:text-zinc-400"
                      placeholder="Etichette (cliente, ufficio…)"
                      value={tagText}
                      onChange={(e) => setTagText(e.target.value)}
                      onBlur={() => edit({ tags: parseTags(tagText) }, true)}
                      onKeyDown={(e) => e.key === "Enter" && (e.currentTarget as HTMLInputElement).blur()}
                    />
                  </label>
                  <span className="flex items-center gap-1.5" title="Promemoria: una notifica del Mac a quest'ora (anche con Skipper in background; se è chiuso, alla riapertura)">
                    {draft.remindAt ? <Bell className={`size-3.5 shrink-0 ${draft.reminded ? "text-zinc-400" : "text-amber-500"}`} /> : <BellOff className="size-3.5 shrink-0 text-zinc-400" />}
                    <WhenField key={`r${draft.id}`} label="Promemoria" value={toLocalInput(draft.remindAt)} onChange={(v) => edit({ remindAt: fromLocalInput(v) }, true)} />
                    {draft.remindAt && draft.reminded && <span className="text-xs text-zinc-500">inviato</span>}
                  </span>
                </div>
                {draft.kind === "meeting" && (
                  <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
                    <span className="flex items-center gap-1.5" title="Data e ora della riunione">
                      <CalendarClock className="size-3.5 shrink-0 text-zinc-400" />
                      <WhenField key={`m${draft.id}`} label="Data della riunione" value={draft.meetingAt ?? ""} onChange={(v) => edit({ meetingAt: v || null })} />
                    </span>
                    <label className="flex min-w-48 flex-1 items-center gap-1.5" title="Partecipanti, separati da virgole">
                      <Users className="size-3.5 shrink-0 text-zinc-400" />
                      <input
                        className="min-w-0 flex-1 bg-transparent outline-none placeholder:text-zinc-400"
                        placeholder="Partecipanti"
                        value={peopleText}
                        onChange={(e) => setPeopleText(e.target.value)}
                        onBlur={() => edit({ attendees: peopleText.split(",").map((s) => s.trim()).filter(Boolean) }, true)}
                        onKeyDown={(e) => e.key === "Enter" && (e.currentTarget as HTMLInputElement).blur()}
                      />
                    </label>
                  </div>
                )}
              </div>
              <div className="flex flex-wrap items-center gap-x-2 gap-y-1 border-b border-zinc-200 px-3 py-1 text-xs whitespace-nowrap text-zinc-500 dark:border-zinc-800">
                <div className="flex shrink-0 overflow-hidden rounded border border-zinc-300 dark:border-zinc-700">
                  {(tooNarrow ? (["edit", "preview"] as const) : (["edit", "split", "preview"] as const)).map((m) => (
                    <button key={m} className={seg(shownView === m)} onClick={() => setView(m)}>
                      {m === "edit" ? "Modifica" : m === "split" ? "Affiancato" : "Anteprima"}
                    </button>
                  ))}
                </div>
                <EditorShortcuts kind="note" />
                {tasks.all > 0 && (
                  <span title="Caselle spuntate: cliccale nell'anteprima, o scrivi [x] al posto di [ ]">
                    {tasks.all - tasks.open}/{tasks.all} fatte
                  </span>
                )}
                <div className="flex-1" />
                {sel && sel.chars >= 10 ? (
                  <span className="text-sky-700 dark:text-sky-400">
                    Selezione: {sel.words === 1 ? "1 parola" : `${sel.words.toLocaleString("it")} parole`}, {sel.chars.toLocaleString("it")} caratteri
                  </span>
                ) : (
                  stats.words > 0 && (
                    <span title="Parole, caratteri e minuti di lettura (200 parole al minuto)">
                      {stats.words === 1 ? "1 parola" : `${stats.words.toLocaleString("it")} parole`} · {stats.chars.toLocaleString("it")} caratteri · {stats.minutes} min
                    </span>
                  )
                )}
                {draft.updatedAt && <span title={`Creata ${whenLabel(draft.createdAt)}`}>Modificata {whenLabel(draft.updatedAt)}</span>}
              </div>
              <div className="flex min-h-0 flex-1">
                <CodeMirror
                  key={draft.id}
                  value={draft.body}
                  height="100%"
                  className={`min-h-0 min-w-0 overflow-hidden text-[13px] ${shownView === "preview" ? "hidden" : "flex-1"}`}
                  theme={resolved}
                  extensions={extensions}
                  onChange={onBody}
                  basicSetup={setup}
                  autoFocus={!fresh}
                  placeholder="Scrivi in Markdown: # titoli, - elenchi, - [ ] cose da fare, **grassetto**…"
                  onCreateEditor={setCmView}
                />
                {shownView !== "edit" && (
                  <div ref={setPreviewEl} className={`relative min-w-0 overflow-y-auto select-text ${shownView === "split" ? "shrink-0 border-l border-zinc-200 dark:border-zinc-800" : "flex-1"}`} style={shownView === "split" ? { width: preview.size, maxWidth: "calc(100% - 240px)" } : undefined}>
                    {shownView === "split" && preview.handle}
                    <article className="mx-auto max-w-3xl px-3 py-4 text-sm @lg:px-6">
                      {draft.body.trim() ? <Markdown source={draft.body} ctx={mdCtx} lineMarks={shownView === "split"} /> : <p className="text-zinc-400">Niente da mostrare.</p>}
                    </article>
                  </div>
                )}
              </div>
            </>
          ) : (
            <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-sm text-zinc-500">
              {loaded && notes.length ? "Scegli una nota dall'elenco." : ""}
              {listMode === "none" && (
                <button className="btn" onClick={showList}>
                  <PanelLeftOpen className="size-4" /> Mostra l'elenco
                </button>
              )}
            </div>
          )}
        </div>
        {draft && !fresh && versionsOpen && listMode !== "full" && (
          <VersionsPanel
            kind="note"
            itemId={draft.id}
            name="nota.md"
            current={draft.body}
            stamp={draft.updatedAt}
            overlay={noteWidth < 700}
            onRestore={async (e) => {
              if (e.version) await restoreVersion(e.version.id);
            }}
            onClose={() => setVersionsOpen(false)}
          />
        )}
      </div>
      {newMenu && <ContextMenu {...newMenu} onClose={() => setNewMenu(null)} />}
    </div>
  );
}

function ListRow({ n, selected, onClick, onDone }: { n: NoteItem; selected: boolean; onClick: () => void; onDone: () => void }) {
  const Icon = KIND_ICON[n.kind];
  const t = taskCount(n.body);
  const sub = selected ? "text-sky-100" : "text-zinc-500";
  const detail = n.kind === "meeting" && n.meetingAt ? whenLabel(n.meetingAt) : snippet(n.body, 90);
  return (
    <div className={`group flex w-full items-start gap-2 rounded-md px-2 py-1.5 text-left ${selected ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"} ${n.done && !selected ? "opacity-60" : ""}`} onClick={onClick} role="button">
      {n.kind === "todo" ? (
        <input type="checkbox" className="mt-1 shrink-0 accent-emerald-600" checked={n.done} title={n.done ? "Segna come da fare" : "Segna come fatto"} onClick={(e) => e.stopPropagation()} onChange={onDone} />
      ) : (
        <Icon className="mt-0.5 size-3.5 shrink-0 opacity-60" />
      )}
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="flex items-center gap-1.5">
          <span className={`truncate font-medium ${n.done ? "line-through" : ""}`}>{noteTitle(n)}</span>
          {n.pinned && <Pin className="size-3 shrink-0 opacity-60" />}
        </span>
        <span className={`flex items-center gap-2 truncate text-xs ${sub}`}>
          {t.all > 0 && (
            <span className="shrink-0 tabular-nums">
              {t.all - t.open}/{t.all}
            </span>
          )}
          {n.remindAt && !n.reminded && !n.done && (
            <span className={`flex shrink-0 items-center gap-0.5 ${selected ? "" : "text-amber-600 dark:text-amber-500"}`}>
              <Bell className="size-3" /> {whenLabel(n.remindAt)}
            </span>
          )}
          {n.done && n.doneAt && <span className="shrink-0">fatta {whenLabel(n.doneAt)}</span>}
          <span className="truncate">{detail || (n.tags.length ? n.tags.map((x) => `#${x}`).join(" ") : "")}</span>
        </span>
      </div>
    </div>
  );
}

/**
 * A date and time, or a button to set one: an empty <input type="datetime-local"> shows today's
 * date in WebKit, as if it were set. ✕ clears it.
 */
function WhenField({ label, value, onChange }: { label: string; value: string; onChange: (v: string) => void }) {
  const [open, setOpen] = useState(false);
  if (!value && !open)
    return (
      <button className="rounded px-1 text-zinc-400 hover:bg-zinc-200 hover:text-zinc-700 dark:hover:bg-zinc-800 dark:hover:text-zinc-200" onClick={() => setOpen(true)}>
        {label}…
      </button>
    );
  return (
    <>
      <input
        type="datetime-local"
        className="field w-auto py-0.5 text-xs"
        autoFocus={!value}
        value={value}
        onChange={(e) => onChange(e.target.value)}
      />
      <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" title={`Togli: ${label.toLowerCase()}`} onClick={() => (setOpen(false), onChange(""))}>
        <X className="size-3.5" />
      </button>
    </>
  );
}
