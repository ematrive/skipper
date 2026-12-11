/**
 * «Prompt» (sub-tab of a project in «Multitasking»): prompts for the project's Claude Code, written
 * with help. Local checks while typing (lib/promptCheck.ts), Claude's suggestions when typing stops,
 * the Intervista (Claude asks, the answers join the prompt), `@` for the repository's files, and
 * «Invia» into the project's tmux session, without Enter. Prompts are notes of kind `prompt`
 * written only here (lib/prompts.ts); the context comes from `projects_brief` (git, CLAUDE.md).
 */
import type { Completion, CompletionContext, CompletionResult } from "@codemirror/autocomplete";
import { forceLinting, linter, type Diagnostic } from "@codemirror/lint";
import type { Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import CodeMirror from "@uiw/react-codemirror";
import { Check, ChevronDown, ClipboardCopy, Loader2, MessageCircleQuestion, MessageSquareText, MoreHorizontal, Plus, RefreshCw, SearchCheck, Send, Settings2, Sparkles, Wand2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { aiAsk, aiBlocked, aiConsent, isCancel, stripFence, useAiVersion, type AiRun } from "../../lib/ai";
import { usePaneSize } from "../../lib/colwidths";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { fuzzy } from "../../lib/fuzzy";
import { markdownEditing } from "../../lib/mdEdit";
import { emptyNote, noteTitle, type NoteItem } from "../../lib/noteText";
import { dropNote, noteBase, notesApi, putNote, useNotes } from "../../lib/notes";
import { notify, notifyError } from "../../lib/notify";
import { projectTmux, type Project, type Session } from "../../lib/projects";
import { appendAnswer, appendLine, atQuery, briefText, changedEnough, draftContext, findQuote, hintsContext, interviewContext, isClaudePane, parseHints, parseIssues, parseQuestions, textToSend, type Answered, type Brief, type Hint, type Issue, type Question } from "../../lib/promptAi";
import { CHECK_IDS, CHECKS, checkPrompt, repeatedRules, type CheckId, type RepeatedRule } from "../../lib/promptCheck";
import { firstPlaceholder, READY_TEMPLATES, withTemplate } from "../../lib/promptTemplates";
import { setSetting, useSettings } from "../../lib/settings";
import { useTheme } from "../../lib/theme";
import { projectsApi } from "../projects/projectsApi";
import { AnalysisSection, reviewMerge, RulesSection } from "./PromptSide";

const SAVE_DELAY = 600;
/** Quiet time before Claude's suggestions are asked. */
const HINTS_DELAY = 2500;
/** Below this many words no suggestion is asked: the prompt is being started. */
const HINTS_MIN_WORDS = 12;
/** The context of the project is read again after this long. */
const BRIEF_TTL = 60_000;

/** Files and definitions of each project's folder, read once per session of the app (`@`). */
const filesCache = new Map<string, Promise<string[]>>();
type Sym = { name: string; kind: string; file: string; line: number };
const symbolsCache = new Map<string, Promise<Sym[]>>();

/** «Sistema» under way: Claude's rewrite, shown as changes from the draft once complete. */
interface Review {
  before: string;
  proposal: string;
  streaming: boolean;
}

const KIND_TONE: Record<Hint["tipo"], string> = {
  domanda: "text-sky-700 dark:text-sky-400",
  mancanza: "text-amber-700 dark:text-amber-400",
  rischio: "text-red-700 dark:text-red-400",
  contraddizione: "text-red-700 dark:text-red-400",
};

const errMsg = (e: unknown) => (e instanceof Error ? e.message : String(e));
const wordCount = (s: string) => s.split(/\s+/).filter(Boolean).length;

async function copy(text: string) {
  const c = await import("@tauri-apps/plugin-clipboard-manager");
  await c.writeText(text);
}

interface Interview {
  questions: Question[];
  i: number;
  answered: Answered[];
  loading: boolean;
  error?: string;
}

export function PromptsPane({ project, serverId, sessions, select, onSend }: { project: Project; serverId: string; sessions: Session[]; select: { id?: string; n: number } | null; onSend: (session: string, text: string) => void }) {
  const { resolved } = useTheme();
  const settings = useSettings();
  const { notes, loaded } = useNotes();
  const aiVersion = useAiVersion();
  const blocked = aiBlocked(aiVersion, settings.aiEnabled);
  const listPane = usePaneSize("prompts:list", { def: 220, min: 160, max: 420 });
  const sidePane = usePaneSize("prompts:side", { edge: "start", def: 320, min: 240, max: 560 });
  const off = settings.promptChecksOff as CheckId[];
  const path = project.devPath;

  const prompts = useMemo(() => notes.filter((n) => n.kind === "prompt" && n.project === project.id).sort((a, b) => (b.updatedAt > a.updatedAt ? 1 : -1)), [notes, project.id]);

  // ---------- the open prompt and its saving (as in «Note») ----------
  const [draft, setDraftState] = useState<NoteItem | null>(null);
  const draftRef = useRef<NoteItem | null>(null);
  const [fresh, setFresh] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const chain = useRef<Promise<unknown>>(Promise.resolve());
  const dirty = useRef(false);
  const viewRef = useRef<EditorView | null>(null);
  // «Sistema» under way: the editor shows Claude's rewrite as changes; saving and suggestions wait.
  const [review, setReview] = useState<Review | null>(null);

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
          if (saved.conflict) notify(`«${noteTitle(saved)}» era cambiato altrove (l'Assistente o un'altra finestra): vale quello che hai scritto qui, l'altro testo è nelle Versioni`, "warn");
          putNote({ ...saved, conflict: undefined });
          const cur = draftRef.current;
          if (cur?.id === saved.id) {
            const next = { ...cur, createdAt: saved.createdAt, updatedAt: saved.updatedAt };
            draftRef.current = next;
            setDraftState(next);
          }
        },
        (e) => notifyError(e, "Prompt non salvato"),
      ),
    );
  }, []);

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

  // The text changed from here (a suggestion, an answer): into the editor too, cursor at the end.
  const setBody = useCallback(
    (body: string) => {
      edit({ body });
      const v = viewRef.current;
      if (v && v.state.doc.toString() !== body) v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: body }, selection: { anchor: body.length }, scrollIntoView: true });
    },
    [edit],
  );

  const open = useCallback(
    (n: NoteItem | null, isNew = false) => {
      flush();
      draftRef.current = n;
      setDraftState(n);
      setFresh(isNew);
    },
    [flush],
  );

  /** A new prompt, empty or from a template (the cursor on its first `<...>`). */
  const create = useCallback(
    (body = "") => {
      open({ ...emptyNote("prompt"), id: crypto.randomUUID(), project: project.id, body }, true);
      const at = firstPlaceholder(body);
      setTimeout(() => {
        const v = viewRef.current;
        if (!v) return;
        // Only on the template's text: by now the user may already be typing in an empty one.
        if (body && v.state.doc.toString() === body) v.dispatch({ selection: { anchor: at.from, head: at.to }, scrollIntoView: true });
        v.focus();
      }, 60);
    },
    [open, project.id],
  );
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const menuAt = (e: React.MouseEvent, items: MenuItem[]) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    setMenu({ x: r.left, y: r.bottom + 4, items });
  };
  const own = settings.promptTemplates;
  const templatesMenu = (e: React.MouseEvent) =>
    menuAt(e, [
      { label: "Vuoto", onClick: () => create() },
      { header: "Modelli" },
      ...READY_TEMPLATES.map((t) => ({ label: t.name, onClick: () => create(t.body) })),
      ...(own.length ? [{ header: "I tuoi modelli" }, ...own.map((t) => ({ label: t.name, onClick: () => create(t.body) }))] : []),
    ]);
  const saveTemplate = async () => {
    const d = draftRef.current;
    if (!d?.body.trim()) return;
    const v = await formDialog({ title: "Salva come modello", body: "I nuovi prompt potranno partire da questo testo (freccia accanto a «Nuovo prompt»). I punti da completare scrivili tra < e >.", fields: [{ name: "name", label: "Nome", value: d.title || noteTitle(d) }], confirmLabel: "Salva" });
    if (!v?.name.trim()) return;
    setSetting("promptTemplates", withTemplate(own, { name: v.name, body: d.body }));
    notify(`Modello «${v.name.trim()}» salvato`);
  };
  const moreMenu = (e: React.MouseEvent) =>
    menuAt(e, [
      { label: "Salva come modello…", onClick: () => void saveTemplate(), disabled: !draftRef.current?.body.trim() },
      ...(own.length ? [{ label: "Elimina un modello", children: own.map((t) => ({ label: t.name, onClick: () => setSetting("promptTemplates", own.filter((x) => x.name !== t.name)) })) }] : []),
      "sep" as const,
      { label: "Elimina il prompt…", onClick: () => draftRef.current && void remove(draftRef.current), disabled: fresh },
    ]);

  useEffect(() => {
    window.addEventListener("beforeunload", flush);
    return () => {
      window.removeEventListener("beforeunload", flush);
      flush();
    };
  }, [flush]);

  // Asked from «Note» or ⌘K; else the last prompt, once the notes are there.
  const lastSelect = useRef(0);
  useEffect(() => {
    if (!loaded) return;
    if (select && select.n !== lastSelect.current) {
      lastSelect.current = select.n;
      const n = select.id ? prompts.find((x) => x.id === select.id) : undefined;
      if (n) return open(n);
    }
    const cur = draftRef.current;
    if (!cur || (!fresh && !prompts.some((x) => x.id === cur.id))) open(prompts[0] ?? null);
  }, [loaded, select, prompts]); // eslint-disable-line react-hooks/exhaustive-deps

  const remove = async (n: NoteItem) => {
    if (!(await confirmDialog({ title: "Eliminare il prompt?", body: `«${noteTitle(n)}» va nel cestino delle Note: si recupera da Note → Versioni per 30 giorni.`, confirmLabel: "Elimina", danger: true }))) return;
    if (draftRef.current?.id === n.id) {
      clearTimeout(timer.current);
      dirty.current = false;
      open(null);
    }
    try {
      await chain.current;
      await notesApi.remove(n.id);
      dropNote(n.id);
    } catch (e) {
      notifyError(e, "Prompt non eliminato");
    }
  };

  // ---------- the project: files for `@`, git and CLAUDE.md ----------
  const [files, setFiles] = useState<string[]>([]);
  useEffect(() => {
    if (!path) return;
    const key = `${serverId}\n${path}`;
    let p = filesCache.get(key);
    if (!p) {
      p = projectsApi.files(serverId, path).catch(() => []);
      filesCache.set(key, p);
    }
    let live = true;
    void p.then((f) => live && setFiles(f));
    return () => {
      live = false;
    };
  }, [serverId, path]);
  const filesRef = useRef(files);
  filesRef.current = files;
  const symbolsRef = useRef<Sym[]>([]);
  useEffect(() => {
    symbolsRef.current = [];
    if (!path) return;
    const key = `${serverId}\n${path}`;
    let p = symbolsCache.get(key);
    if (!p) {
      p = projectsApi.symbols(serverId, path).catch(() => []);
      symbolsCache.set(key, p);
    }
    let live = true;
    void p.then((v) => live && (symbolsRef.current = v));
    return () => {
      live = false;
    };
  }, [serverId, path]);

  const brief = useRef<{ at: number; b: Brief | null }>({ at: 0, b: null });
  // The same, for what is shown (the rules already in CLAUDE.md).
  const [briefNow, setBriefNow] = useState<Brief | null>(null);
  const getBrief = useCallback(async (): Promise<Brief | null> => {
    if (!path) return null;
    if (Date.now() - brief.current.at < BRIEF_TTL) return brief.current.b;
    try {
      brief.current = { at: Date.now(), b: await projectsApi.brief(serverId, path) };
    } catch {
      brief.current = { at: Date.now(), b: null };
    }
    setBriefNow(brief.current.b);
    return brief.current.b;
  }, [serverId, path]);
  useEffect(() => {
    void getBrief();
  }, [getBrief]);

  // ---------- the editor ----------
  const [lang, setLang] = useState<Extension>([]);
  useEffect(() => {
    void import("@codemirror/lang-markdown").then((m) => setLang(m.markdown()));
  }, []);
  const offRef = useRef(off);
  offRef.current = off;
  const extensions = useMemo(() => {
    const fileSource = (ctx: CompletionContext): CompletionResult | null => {
      const line = ctx.state.doc.lineAt(ctx.pos);
      const q = atQuery(line.text.slice(0, ctx.pos - line.from));
      if (q === null || (!filesRef.current.length && !symbolsRef.current.length)) return null;
      const scored: { s: number; c: Completion }[] = [];
      for (const f of filesRef.current) {
        const s = fuzzy(f, q);
        if (s !== null) scored.push({ s, c: { label: f, type: "text" } });
      }
      // A definition: written as `Name` (file:line), the «@» included in what is replaced.
      if (q)
        for (const d of symbolsRef.current) {
          const s = fuzzy(d.name, q);
          if (s === null) continue;
          const where = `${d.file}:${d.line}`;
          scored.push({ s, c: { label: d.name, detail: `${d.kind} · ${where}`, type: "function", apply: (view, _c, from, to) => view.dispatch({ changes: { from: from - 1, to, insert: `\`${d.name}\` (${where})` }, userEvent: "input.complete" }) } });
        }
      scored.sort((a, b) => b.s - a.s);
      return { from: ctx.pos - q.length, options: scored.slice(0, 50).map((x) => x.c), filter: false };
    };
    return [
      lang,
      markdownEditing(() => [], [fileSource]),
      EditorView.lineWrapping,
      linter((view) => checkPrompt(view.state.doc.toString(), offRef.current).marks.map((m): Diagnostic => ({ from: m.from, to: m.to, severity: "info", message: m.message })), { delay: 400 }),
    ];
  }, [lang]);
  const reviewBefore = review && !review.streaming ? review.before : null;
  const reviewExtensions = useMemo(() => (reviewBefore === null ? [] : [lang, EditorView.lineWrapping, reviewMerge(reviewBefore)]), [lang, reviewBefore]);
  const setup = useMemo(() => ({ autocompletion: false, lineNumbers: false, foldGutter: false, highlightActiveLine: false, crosshairCursor: true }), []);
  useEffect(() => {
    if (viewRef.current) forceLinting(viewRef.current);
  }, [off]);

  const body = draft?.body ?? "";
  const checks = useMemo(() => checkPrompt(body, off), [body, off]);
  const [checksMenu, setChecksMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const toggleCheck = (id: CheckId) => setSetting("promptChecksOff", off.includes(id) ? off.filter((x) => x !== id) : [...off, id]);

  // ---------- Claude's suggestions, when typing stops ----------
  const [hints, setHints] = useState<Hint[]>([]);
  const [hintsBusy, setHintsBusy] = useState(false);
  const [hintsErr, setHintsErr] = useState<string | null>(null);
  const dismissed = useRef<string[]>([]);
  const lastAsked = useRef("");
  const hintsRun = useRef<AiRun | null>(null);
  const draftId = draft?.id;
  // Another prompt: its own suggestions.
  useEffect(() => {
    hintsRun.current?.cancel();
    setHints([]);
    setHintsErr(null);
    dismissed.current = [];
    lastAsked.current = draftRef.current?.body ?? "";
  }, [draftId]);
  const askHints = useCallback(
    async (force = false) => {
      const text = draftRef.current?.body ?? "";
      if (!force && (!changedEnough(lastAsked.current, text) || wordCount(text) < HINTS_MIN_WORDS)) return;
      lastAsked.current = text;
      hintsRun.current?.cancel();
      setHintsBusy(true);
      setHintsErr(null);
      try {
        const b = await getBrief();
        const run = aiAsk("promptHints", hintsContext(text, briefText(b, project.name), dismissed.current), { model: "haiku" });
        hintsRun.current = run;
        const list = parseHints(await run.done);
        if (hintsRun.current === run) setHints(list);
      } catch (e) {
        if (!isCancel(e)) setHintsErr(errMsg(e));
      } finally {
        setHintsBusy(false);
      }
    },
    [getBrief, project.name],
  );
  const hintsOn = settings.promptHints && !blocked && settings.aiConsent && !review;
  useEffect(() => {
    if (!hintsOn || !draftId) return;
    const t = setTimeout(() => void askHints(), HINTS_DELAY);
    return () => clearTimeout(t);
  }, [body, hintsOn, draftId, askHints]);
  useEffect(() => () => hintsRun.current?.cancel(), []);
  const acceptHint = (h: Hint) => {
    setBody(appendLine(draftRef.current?.body ?? "", h.aggiunta ?? h.testo));
    setHints((v) => v.filter((x) => x !== h));
  };
  const dismissHint = (h: Hint) => {
    dismissed.current = [...dismissed.current, h.testo].slice(-30);
    setHints((v) => v.filter((x) => x !== h));
  };

  // ---------- the Intervista ----------
  const [iv, setIv] = useState<Interview | null>(null);
  const [answer, setAnswer] = useState("");
  const ivRun = useRef<AiRun | null>(null);
  useEffect(() => {
    ivRun.current?.cancel();
    setIv(null);
  }, [draftId]);
  const interview = async (answered: Answered[] = []) => {
    if (!(await aiConsent())) return;
    flush();
    setAnswer("");
    setIv({ questions: [], i: 0, answered, loading: true });
    try {
      const b = await getBrief();
      const run = aiAsk("promptInterview", interviewContext(draftRef.current?.body ?? "", briefText(b, project.name), answered));
      ivRun.current = run;
      const questions = parseQuestions(await run.done);
      setIv({ questions, i: 0, answered, loading: false });
    } catch (e) {
      if (isCancel(e)) setIv(null);
      else setIv({ questions: [], i: 0, answered, loading: false, error: errMsg(e) });
    }
  };
  const reply = (risposta: string) => {
    if (!iv) return;
    const q = iv.questions[iv.i];
    if (!q) return;
    const a = { domanda: q.domanda, risposta: risposta.trim() };
    if (a.risposta) setBody(appendAnswer(draftRef.current?.body ?? "", a));
    setIv({ ...iv, i: iv.i + 1, answered: [...iv.answered, a] });
    setAnswer("");
  };

  // ---------- «Sistema»: Claude rewrites, the changes are reviewed ----------
  const reviewRun = useRef<AiRun | null>(null);
  const reviewText = useRef("");
  // Bumped by Annulla and by every new request: an answer that arrives later is ignored.
  const reviewGen = useRef(0);
  useEffect(() => {
    reviewGen.current++;
    reviewRun.current?.cancel();
    setReview(null);
  }, [draftId]);
  const rewrite = async () => {
    if (!(await aiConsent())) return;
    flush();
    const before = draftRef.current?.body ?? "";
    if (!before.trim()) return;
    // The editor goes away during the review (a new one comes back after it).
    viewRef.current = null;
    // Anything added to the draft now would be lost with Applica; the quotes would be stale anyway.
    issuesGen.current++;
    issuesRun.current?.cancel();
    setIssues(null);
    const gen = ++reviewGen.current;
    setReview({ before, proposal: "", streaming: true });
    try {
      const b = await getBrief();
      if (gen !== reviewGen.current) return;
      const run = aiAsk("promptRewrite", draftContext(before, briefText(b, project.name)), { onText: (t) => gen === reviewGen.current && setReview((r) => r && { ...r, proposal: t }) });
      reviewRun.current = run;
      const proposal = stripFence(await run.done);
      if (gen !== reviewGen.current) return;
      if (!proposal) throw new Error("Claude non ha proposto niente");
      reviewText.current = proposal;
      setReview((r) => r && { ...r, proposal, streaming: false });
    } catch (e) {
      if (gen !== reviewGen.current) return;
      setReview(null);
      if (!isCancel(e)) notifyError(e, "Sistema non riuscito");
    }
  };
  const applyReview = () => {
    if (!review || review.streaming) return;
    edit({ body: reviewText.current }, true);
    setReview(null);
    setTimeout(() => viewRef.current?.focus(), 30);
  };
  const dropReview = () => {
    reviewGen.current++;
    reviewRun.current?.cancel();
    setReview(null);
  };

  // ---------- «Analizza» ----------
  const [issues, setIssues] = useState<Issue[] | null>(null);
  const [issuesBusy, setIssuesBusy] = useState(false);
  const [issuesErr, setIssuesErr] = useState<string | null>(null);
  const issuesRun = useRef<AiRun | null>(null);
  const issuesGen = useRef(0);
  useEffect(() => {
    issuesGen.current++;
    issuesRun.current?.cancel();
    setIssues(null);
  }, [draftId]);
  const analyze = async () => {
    if (!(await aiConsent())) return;
    flush();
    setIssues([]);
    setIssuesErr(null);
    setIssuesBusy(true);
    const gen = ++issuesGen.current;
    try {
      const b = await getBrief();
      if (gen !== issuesGen.current) return;
      const run = aiAsk("promptAnalyze", draftContext(draftRef.current?.body ?? "", briefText(b, project.name)));
      issuesRun.current = run;
      const found = parseIssues(await run.done);
      if (gen === issuesGen.current) setIssues(found);
    } catch (e) {
      if (gen !== issuesGen.current) return;
      if (isCancel(e)) setIssues(null);
      else setIssuesErr(errMsg(e));
    } finally {
      if (gen === issuesGen.current) setIssuesBusy(false);
    }
  };
  const showIssue = (i: Issue) => {
    const v = viewRef.current;
    const at = v && findQuote(v.state.doc.toString(), i.citazione);
    if (!v || !at) return;
    v.dispatch({ selection: { anchor: at.from, head: at.to }, scrollIntoView: true });
    v.focus();
  };

  // ---------- rules repeated across the project's prompts → CLAUDE.md ----------
  const ignoredRules = settings.promptIgnoredRules[project.id];
  // Added in this session: the brief reads only the first 20 KB of CLAUDE.md, and the rules go at its end.
  const [appended, setAppended] = useState<string[]>([]);
  const rules = useMemo(() => (briefNow ? repeatedRules(prompts.map((n) => n.body), briefNow.claudeMd, [...(ignoredRules ?? []), ...appended]) : []), [prompts, briefNow, ignoredRules, appended]);
  const [rulesBusy, setRulesBusy] = useState(false);
  const addRules = async (list: RepeatedRule[]) => {
    const ok = await confirmDialog({
      title: list.length > 1 ? `Aggiungere ${list.length} regole a CLAUDE.md?` : "Aggiungere la regola a CLAUDE.md?",
      body: `${list.map((r) => `• ${r.text}`).join("\n")}\n\nIn fondo a ${path}/CLAUDE.md sul server di sviluppo, sotto «## Regole» (creato se manca). Skipper aggiunge soltanto, non cambia il resto del file. Il commit lo fai tu.`,
      confirmLabel: "Aggiungi",
    });
    if (!ok) return;
    setRulesBusy(true);
    try {
      await projectsApi.appendClaudeMd(serverId, path, list.map((r) => r.text));
      setAppended((a) => [...a, ...list.map((r) => r.key)]);
      notify(list.length > 1 ? `${list.length} regole aggiunte a CLAUDE.md` : "Regola aggiunta a CLAUDE.md");
      brief.current = { at: 0, b: brief.current.b };
      await getBrief();
    } catch (e) {
      notifyError(e, "CLAUDE.md non aggiornato");
    } finally {
      setRulesBusy(false);
    }
  };
  const ignoreRule = (r: RepeatedRule) => setSetting("promptIgnoredRules", { ...settings.promptIgnoredRules, [project.id]: [...(ignoredRules ?? []), r.key] });

  // ---------- sending ----------
  const withClaude = sessions.filter((s) => s.claude.length > 0);
  const choices = withClaude.length ? withClaude : sessions;
  const [session, setSession] = useState("");
  // The state is read every 30 s: until then, the project's own session (checked live before pasting).
  const target = choices.find((s) => s.name === session)?.name ?? choices.find((s) => s.attached)?.name ?? choices[0]?.name ?? projectTmux(project);
  const [sending, setSending] = useState(false);
  const textNow = async () => textToSend(draftRef.current?.body ?? "", settings.promptGit ? await getBrief() : null, settings.promptGit);
  const copyPrompt = async () => {
    flush();
    const t = await textNow();
    if (!t) return;
    await copy(t).then(() => notify("Prompt copiato"), (e) => notifyError(e, "Prompt non copiato"));
  };
  const send = async () => {
    flush();
    const text = await textNow();
    if (!text || !target) return;
    setSending(true);
    try {
      // Read now: the state of the server may be half a minute old, and a multi-line paste into a
      // shell could run line by line.
      const pane = await projectsApi.activePane(serverId, target);
      if (!pane) return notify(`La sessione tmux «${target}» non c'è più: riapri il progetto o usa Copia`, "warn");
      if (pane.inMode) return notify(`La sessione «${target}» è in modalità scorrimento: premi q nel terminale e riprova`, "warn");
      if (pane.shellMode) return notify(`Claude Code in «${target}» è in modalità shell (!): con Invio il prompt partirebbe come comando. Esci con ⌫ nel campo vuoto e riprova`, "warn", { ms: 8000 });
      if (!isClaudePane(pane.command)) {
        await copy(text).catch(() => {});
        return notify(`In «${target}» non c'è Claude Code in primo piano (c'è «${pane.command || "?"}»): non incollo, il prompt è negli appunti`, "warn", { ms: 8000 });
      }
      // The terminal pastes it, once its program asked for bracketed paste (and says so).
      onSend(target, text);
    } catch (e) {
      notifyError(e, "Prompt non inviato");
    } finally {
      setSending(false);
    }
  };

  // ---------- view ----------
  const q = iv?.questions[iv.i];
  return (
    <div className="flex h-full min-h-0">
      <aside className="relative flex shrink-0 flex-col border-r border-zinc-200 dark:border-zinc-800" style={{ width: listPane.size }}>
        <div className="flex items-center gap-1 border-b border-zinc-200 p-2 dark:border-zinc-800">
          <div className="flex flex-1">
            <button className="btn btn-primary flex-1 justify-center rounded-r-none" onClick={() => create()} title="Un nuovo prompt vuoto per questo progetto">
              <Plus className="size-4" /> Nuovo prompt
            </button>
            <button className="btn btn-primary rounded-l-none border-l-sky-700 px-1.5" onClick={templatesMenu} title="Parti da un modello" data-prompt-templates>
              <ChevronDown className="size-4" />
            </button>
          </div>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto p-1 text-sm">
          {fresh && draft && <Row n={draft} selected onClick={() => {}} />}
          {prompts.map((n) => (
            <Row key={n.id} n={draftRef.current?.id === n.id && draft ? draft : n} selected={draft?.id === n.id} onClick={() => open(n)} />
          ))}
          {loaded && !prompts.length && !fresh && <p className="p-2 text-xs text-zinc-500">Nessun prompt. Scrivi le idee come vengono: i controlli e Claude ti aiutano a non lasciare fuori niente.</p>}
        </div>
        {listPane.handle}
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        {draft ? (
          <>
            <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
              <input className="field min-w-0 flex-1 font-medium" value={draft.title} placeholder="Titolo (se vuoto, la prima riga)" onChange={(e) => edit({ title: e.target.value })} />
              <button className="btn" onClick={moreMenu} title="Modelli, elimina…" data-prompt-more>
                <MoreHorizontal className="size-4" />
              </button>
            </div>
            {review ? (
              <>
                <div className="flex items-center gap-2 border-b border-violet-300 bg-violet-50 px-3 py-1.5 text-xs dark:border-violet-900 dark:bg-violet-950/40">
                  <Wand2 className="size-4 text-violet-600" />
                  <span className="flex-1">{review.streaming ? "Claude riordina il prompt…" : "La proposta di Claude, con le differenze dal tuo testo: «↶ Tieni il mio» rimette un blocco com'era. Puoi anche modificarla."}</span>
                  {!review.streaming && (
                    <button className="btn btn-primary px-2 py-0.5 text-xs" onClick={applyReview}>
                      <Check className="size-3.5" /> Applica
                    </button>
                  )}
                  <button className="btn px-2 py-0.5 text-xs" onClick={dropReview} title="Lascia il prompt com'era">
                    Annulla
                  </button>
                </div>
                {review.streaming ? (
                  <pre className="min-h-0 flex-1 overflow-auto px-4 py-2 font-mono text-[13px] whitespace-pre-wrap text-zinc-500">{review.proposal || "…"}</pre>
                ) : (
                  <CodeMirror
                    key={`review-${draft.id}`}
                    value={review.proposal}
                    height="100%"
                    className="min-h-0 flex-1 overflow-hidden text-[13px]"
                    theme={resolved}
                    extensions={reviewExtensions}
                    onChange={(v) => (reviewText.current = v)}
                    basicSetup={setup}
                  />
                )}
              </>
            ) : (
            <CodeMirror
              key={draft.id}
              value={draft.body}
              height="100%"
              className="min-h-0 flex-1 overflow-hidden text-[13px]"
              theme={resolved}
              extensions={extensions}
              onChange={(v) => edit({ body: v })}
              basicSetup={setup}
              autoFocus
              placeholder="Butta giù le idee, anche a punti. @ per citare un file del progetto."
              onCreateEditor={(v) => (viewRef.current = v)}
            />
            )}
            <div className="flex flex-wrap items-center gap-2 border-t border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
              <label className="flex items-center gap-1 text-zinc-600 dark:text-zinc-400" title="Aggiunge al testo inviato branch, file modificati e ultimi commit">
                <input type="checkbox" checked={settings.promptGit} onChange={(e) => setSetting("promptGit", e.target.checked)} /> Includi stato git
              </label>
              <span className="flex-1" />
              <button className="btn" onClick={() => void copyPrompt()} disabled={!body.trim() || !!review}>
                <ClipboardCopy className="size-4" /> Copia
              </button>
              {choices.length > 1 && (
                <select className="field w-auto" value={target} onChange={(e) => setSession(e.target.value)} title="La sessione tmux dove incollare">
                  {choices.map((s) => (
                    <option key={s.name} value={s.name}>
                      {s.name}
                      {s.claude.length ? " · Claude Code" : ""}
                    </option>
                  ))}
                </select>
              )}
              <button
                className="btn btn-primary"
                onClick={() => void send()}
                disabled={!body.trim() || !target || sending || !!review}
                title={`Incolla il prompt nel Claude Code della sessione «${target}», senza premere Invio`}
              >
                {sending ? <Loader2 className="size-4 animate-spin" /> : <Send className="size-4" />} Invia a Claude Code
              </button>
            </div>
          </>
        ) : (
          <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-sm text-zinc-500">
            <MessageSquareText className="size-8 opacity-40" />
            <div className="flex gap-1">
              <button className="btn btn-primary" onClick={() => create()}>
                <Plus className="size-4" /> Nuovo prompt
              </button>
              <button className="btn" onClick={templatesMenu}>
                Da un modello <ChevronDown className="size-4" />
              </button>
            </div>
          </div>
        )}
      </div>

      {draft && (
        <aside className="relative shrink-0 border-l border-zinc-200 text-sm dark:border-zinc-800" style={{ width: sidePane.size }}>
          {sidePane.handle}
          <div className="h-full overflow-y-auto">
          {/* The Intervista */}
          <section className="border-b border-zinc-200 p-3 dark:border-zinc-800">
            {!iv ? (
              <div className="grid grid-cols-3 gap-1">
                <button className="btn flex-col justify-center gap-0.5 px-1 py-1 text-xs" onClick={() => void interview()} disabled={!!blocked || !body.trim() || !!review} title={blocked ?? "Claude ti fa poche domande sulle lacune del prompt; le risposte finiscono nel prompt, sotto «Chiarimenti»"}>
                  <MessageCircleQuestion className="size-4 text-violet-600" /> Intervista
                </button>
                <button className="btn flex-col justify-center gap-0.5 px-1 py-1 text-xs" onClick={() => void rewrite()} disabled={!!blocked || !body.trim() || !!review} title={blocked ?? "Claude riordina la bozza in un prompt strutturato, con le tue parole; vedi le differenze e scegli cosa tenere"}>
                  <Wand2 className="size-4 text-violet-600" /> Sistema
                </button>
                <button className="btn flex-col justify-center gap-0.5 px-1 py-1 text-xs" onClick={() => void analyze()} disabled={!!blocked || !body.trim() || !!review || issuesBusy} title={blocked ?? "Claude elenca ambiguità, informazioni mancanti e rischi, dal più grave"}>
                  <SearchCheck className="size-4 text-violet-600" /> Analizza
                </button>
              </div>
            ) : (
              <div className="flex flex-col gap-2">
                <div className="flex items-center gap-2">
                  <MessageCircleQuestion className="size-4 text-violet-600" />
                  <span className="flex-1 font-medium">Intervista</span>
                  {iv.questions.length > 0 && iv.i < iv.questions.length && (
                    <span className="text-xs text-zinc-500">
                      {iv.i + 1} di {iv.questions.length}
                    </span>
                  )}
                  <button
                    className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800"
                    title="Chiudi l'intervista"
                    onClick={() => {
                      ivRun.current?.cancel();
                      setIv(null);
                    }}
                  >
                    <X className="size-3.5" />
                  </button>
                </div>
                {iv.loading ? (
                  <p className="flex items-center gap-2 text-xs text-zinc-500">
                    <Loader2 className="size-3.5 animate-spin" /> Claude legge il prompt…
                  </p>
                ) : iv.error ? (
                  <p className="text-xs text-red-600">{iv.error}</p>
                ) : q ? (
                  <>
                    <p>{q.domanda}</p>
                    {q.perche && <p className="text-xs text-zinc-500">{q.perche}</p>}
                    {q.opzioni.length > 0 && (
                      <div className="flex flex-wrap gap-1">
                        {q.opzioni.map((o) => (
                          <button key={o} className="btn px-2 py-0.5 text-xs" onClick={() => reply(o)}>
                            {o}
                          </button>
                        ))}
                      </div>
                    )}
                    <textarea
                      className="field h-16 resize-y py-1"
                      value={answer}
                      placeholder="La tua risposta (⌘↩ per aggiungerla)"
                      onChange={(e) => setAnswer(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
                          e.preventDefault();
                          reply(answer);
                        }
                      }}
                    />
                    <div className="flex gap-1">
                      <button className="btn btn-primary flex-1 justify-center" onClick={() => reply(answer)} disabled={!answer.trim()}>
                        Aggiungi
                      </button>
                      <button className="btn" onClick={() => reply("")} title="Passa alla prossima domanda senza aggiungere niente">
                        Salta
                      </button>
                    </div>
                  </>
                ) : (
                  <>
                    <p className="text-xs text-zinc-500">{iv.questions.length ? "Domande finite: le risposte sono nel prompt, sotto «Chiarimenti»." : "Claude non ha domande: il prompt sembra completo."}</p>
                    <button className="btn justify-center" onClick={() => void interview(iv.answered)}>
                      <RefreshCw className="size-4" /> Altre domande
                    </button>
                  </>
                )}
              </div>
            )}
          </section>

          {issues !== null && (
            <AnalysisSection
              issues={issues}
              busy={issuesBusy}
              error={issuesErr}
              onShow={showIssue}
              onAdd={(i) => {
                if (i.proposta) setBody(appendLine(draftRef.current?.body ?? "", i.proposta));
                setIssues((v) => v && v.filter((x) => x !== i));
              }}
              onDrop={(i) => setIssues((v) => v && v.filter((x) => x !== i))}
              onClose={() => {
                issuesGen.current++;
                issuesRun.current?.cancel();
                setIssuesBusy(false);
                setIssues(null);
              }}
            />
          )}
          {rules.length > 0 && path && <RulesSection rules={rules} busy={rulesBusy} onAdd={(r) => void addRules(r)} onIgnore={ignoreRule} />}
          {/* Local checks */}
          <section className="border-b border-zinc-200 p-3 dark:border-zinc-800">
            <div className="mb-1 flex items-center gap-2">
              <span className="flex-1 text-xs font-semibold tracking-wide text-zinc-500 uppercase">Controlli</span>
              <button
                className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800"
                title="Scegli i controlli"
                onClick={(e) => {
                  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                  setChecksMenu({ x: r.left - 180, y: r.bottom + 4, items: CHECK_IDS.map((id) => ({ label: `${off.includes(id) ? "  " : "✓ "}${CHECKS[id].label}`, onClick: () => toggleCheck(id) })) });
                }}
              >
                <Settings2 className="size-3.5" />
              </button>
            </div>
            {checks.missing.length === 0 ? (
              <p className="text-xs text-zinc-500">{wordCount(body) < 15 ? "Scrivi ancora un po'." : "Niente da segnalare."}</p>
            ) : (
              <ul className="flex flex-col gap-1.5">
                {checks.missing.map((m) => (
                  <li key={m.id} className="text-xs">
                    <span className="font-medium text-amber-700 dark:text-amber-400">{m.label}</span>
                    {m.found && <span className="text-zinc-500"> · {m.found.map((f) => `«${f}»`).join(", ")}</span>}
                    <p className="text-zinc-500">{m.hint}</p>
                  </li>
                ))}
              </ul>
            )}
          </section>

          {/* Claude's suggestions */}
          <section className="p-3">
            <div className="mb-1 flex items-center gap-2">
              <Sparkles className="size-3.5 text-violet-600" />
              <span className="flex-1 text-xs font-semibold tracking-wide text-zinc-500 uppercase">Suggerimenti di Claude</span>
              {hintsBusy && <Loader2 className="size-3.5 animate-spin text-zinc-400" />}
              {settings.promptHints && !blocked && settings.aiConsent && (
                <button className="rounded p-0.5 hover:bg-zinc-200 disabled:opacity-40 dark:hover:bg-zinc-800" title="Chiedi di nuovo adesso" disabled={hintsBusy || !body.trim()} onClick={() => void askHints(true)}>
                  <RefreshCw className="size-3.5" />
                </button>
              )}
              <label className="flex items-center gap-1 text-xs text-zinc-500" title="Quando smetti di scrivere, Claude (Haiku) rilegge il prompt e propone domande e aggiunte">
                <input type="checkbox" checked={settings.promptHints} onChange={(e) => setSetting("promptHints", e.target.checked)} /> attivi
              </label>
            </div>
            {blocked ? (
              <p className="text-xs text-zinc-500">{blocked}</p>
            ) : !settings.promptHints ? (
              <p className="text-xs text-zinc-500">Spenti: restano i controlli e l'Intervista.</p>
            ) : !settings.aiConsent ? (
              <button className="btn w-full justify-center text-xs" onClick={() => void aiConsent().then((ok) => ok && void askHints(true))}>
                Usa l'Assistente per i suggerimenti
              </button>
            ) : (
              <>
                {hintsErr && <p className="mb-1 text-xs text-red-600">{hintsErr}</p>}
                {hints.length === 0 ? (
                  <p className="text-xs text-zinc-500">{hintsBusy ? "Claude rilegge il prompt…" : wordCount(body) < HINTS_MIN_WORDS ? "Arrivano quando il prompt prende forma e smetti di scrivere." : "Nessun suggerimento per ora."}</p>
                ) : (
                  <ul className="flex flex-col gap-2">
                    {hints.map((h) => (
                      <li key={h.testo} className="rounded border border-zinc-200 p-2 text-xs dark:border-zinc-800">
                        <p>
                          <span className={`font-medium ${KIND_TONE[h.tipo]}`}>{h.tipo}</span> · {h.testo}
                        </p>
                        {h.aggiunta && <p className="mt-1 font-mono text-[11px] text-zinc-500">+ {h.aggiunta}</p>}
                        <div className="mt-1 flex justify-end gap-1">
                          <button className="btn px-1.5 py-0.5 text-xs" title={h.aggiunta ? "Aggiunge la riga in fondo al prompt" : "Aggiunge il suggerimento in fondo al prompt"} disabled={!!review} onClick={() => acceptHint(h)}>
                            <Check className="size-3.5" /> Aggiungi
                          </button>
                          <button className="btn px-1.5 py-0.5 text-xs" title="Scarta: Claude non lo propone più per questo prompt" onClick={() => dismissHint(h)}>
                            <X className="size-3.5" />
                          </button>
                        </div>
                      </li>
                    ))}
                  </ul>
                )}
              </>
            )}
          </section>
          </div>
        </aside>
      )}
      {checksMenu && <ContextMenu {...checksMenu} onClose={() => setChecksMenu(null)} />}
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
    </div>
  );
}

function Row({ n, selected, onClick }: { n: NoteItem; selected: boolean; onClick: () => void }) {
  return (
    <div className={`flex cursor-default flex-col rounded-md px-2 py-1.5 ${selected ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`} onClick={onClick} role="button">
      <span className="truncate font-medium">{noteTitle(n) || "Nuovo prompt"}</span>
      <span className={`truncate text-xs ${selected ? "text-sky-100" : "text-zinc-500"}`}>{n.body.replace(/\s+/g, " ").slice(0, 80) || "vuoto"}</span>
    </div>
  );
}
