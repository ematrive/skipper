/**
 * Side panel of the Assistente: the answer of Claude Code while it is written (markdown), with
 * copy / insert on code blocks, retry and follow-up questions. One at a time, opened from
 * anywhere with `openAiPanel`; mounted once in App.
 */
import { closeChat } from "./chatStore";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, Copy, CornerDownLeft, Loader2, RotateCcw, Sparkles, Square, X } from "lucide-react";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { aiAsk, isCancel, type AiRun, type AiTask } from "../../lib/ai";
import { usePaneSize } from "../../lib/colwidths";
import { notify } from "../../lib/notify";
import { Markdown } from "../help/Markdown";
import { clipboardWrite } from "../terminal/TerminalPane";

export interface AiContextText {
  text: string;
  truncated?: boolean;
}

export interface AiPanelRequest {
  title: string;
  task: AiTask;
  /** The text sent with the request, or how to get it (read when the request starts). */
  context: string | (() => Promise<AiContextText>);
  /** What the context is («query e schema di shop»), shown in the panel. */
  contextLabel?: string;
  /** The context can be left out (palette). */
  contextOptional?: boolean;
  question?: string;
  /** «Inserisci» on code blocks (or on the whole answer when there is none). */
  insert?: { label: string; run: (text: string) => void | Promise<void> };
  /** Red border: what is proposed is for a production server. */
  production?: boolean;
  /** The answer is a file to save as it is: shown as plain text, «Inserisci» takes all of it. */
  raw?: boolean;
  /** An answer already there (no request): shown, with follow-ups possible. */
  answer?: string;
}

let current: { req: AiPanelRequest; n: number } | null = null;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());

export function openAiPanel(req: AiPanelRequest) {
  closeChat();
  current = { req, n: (current?.n ?? 0) + 1 };
  emit();
}
export function closeAiPanel() {
  current = null;
  emit();
}

const usePanel = () =>
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => current,
  );

interface Turn {
  question?: string;
  text: string;
  status: "running" | "done" | "error";
  error?: string;
}

export function AiPanelHost() {
  const p = usePanel();
  return p ? <AiPanel key={p.n} req={p.req} /> : null;
}

function AiPanel({ req }: { req: AiPanelRequest }) {
  const { size, handle } = usePaneSize("ai:panel", { axis: "x", edge: "start", def: 460, min: 320, max: 1000, reserve: 320 });
  const [turns, setTurns] = useState<Turn[]>([]);
  const [useContext, setUseContext] = useState(true);
  const [follow, setFollow] = useState("");
  const run = useRef<AiRun | null>(null);
  const ctx = useRef<AiContextText | null>(null);
  const bottom = useRef<HTMLDivElement>(null);
  /** Bumped when the panel goes away: a request still reading its context stops there. */
  const gen = useRef(0);

  const ask = async (question: string | undefined, history: Turn[]) => {
    const i = history.length;
    const g = gen.current;
    setTurns([...history, { question, text: "", status: "running" }]);
    const patch = (t: Partial<Turn>) => setTurns((all) => all.map((x, j) => (j === i ? { ...x, ...t } : x)));
    try {
      if (!ctx.current) ctx.current = typeof req.context === "string" ? { text: req.context } : await req.context();
      if (g !== gen.current) return;
      const base = useContext ? ctx.current.text : "";
      // A follow-up carries the previous answers.
      const prev = history.filter((t) => t.status === "done").map((t) => `${t.question ? `Domanda: ${t.question}\n` : ""}Risposta:\n${t.text}`);
      const context = prev.length ? `${base}\n\n<conversazione_precedente>\n${prev.join("\n\n")}\n</conversazione_precedente>` : base;
      // With «Inserisci» the follow-ups keep the task: its answer is still what gets inserted
      // (same rules: nothing masked, nothing cut).
      const r = aiAsk(i === 0 || req.insert ? req.task : "ask", context, { question, truncated: useContext && ctx.current.truncated, onText: (text) => patch({ text }) });
      run.current = r;
      const text = await r.done;
      patch({ text, status: "done" });
    } catch (e) {
      patch({ status: "error", error: isCancel(e) ? "Annullato" : e instanceof Error ? e.message : String(e) });
    } finally {
      run.current = null;
    }
  };

  // «Chiedi a Claude» without a question yet: wait for it in the field below.
  const waiting = req.task === "ask" && !req.question?.trim();
  useEffect(() => {
    if (req.answer !== undefined) setTurns([{ text: req.answer, status: "done" }]);
    else if (!waiting) void ask(req.question, []);
    return () => {
      gen.current++;
      run.current?.cancel();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [turns]);

  const running = turns.some((t) => t.status === "running");
  const last = turns[turns.length - 1];
  const insert = async (text: string) => {
    try {
      await req.insert?.run(text);
    } catch (e) {
      notify(e instanceof Error ? e.message : String(e), "err");
    }
  };

  const code = (body: string, lang: string, key: string) => (
    <div key={key} className="group/code relative my-2">
      <pre className={`overflow-auto rounded-md bg-zinc-100 p-2.5 pr-16 font-mono text-xs select-text dark:bg-zinc-950 ${req.production ? "ring-1 ring-red-400" : ""}`}>{body}</pre>
      <span className="absolute top-1 right-1 flex gap-0.5 opacity-60 group-hover/code:opacity-100">
        {req.insert && (
          <button className="rounded bg-white/80 p-1 hover:bg-white dark:bg-zinc-800/80 dark:hover:bg-zinc-700" title={req.insert.label} onClick={() => void insert(body)}>
            <CornerDownLeft className="size-3.5" />
          </button>
        )}
        <button className="rounded bg-white/80 p-1 hover:bg-white dark:bg-zinc-800/80 dark:hover:bg-zinc-700" title={`Copia${lang ? ` (${lang})` : ""}`} onClick={() => void clipboardWrite(body).then(() => notify("Copiato"))}>
          <Copy className="size-3.5" />
        </button>
      </span>
    </div>
  );
  const md = { image: () => undefined, link: (href: string) => void (/^https?:/.test(href) && openUrl(href)), code };

  return (
    <aside
      className={`anim-fade fixed top-0 right-0 bottom-0 z-40 flex flex-col border-l bg-white text-sm shadow-2xl dark:bg-zinc-900 ${req.production ? "border-red-400" : "border-zinc-200 dark:border-zinc-800"}`}
      style={{ width: size }}
      onKeyDown={(e) => e.key === "Escape" && (running ? run.current?.cancel() : closeAiPanel())}
    >
      {handle}
      <header className="flex items-center gap-2 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800">
        <Sparkles className="size-4 shrink-0 text-violet-500" />
        <span className="min-w-0 flex-1 truncate font-semibold">{req.title}</span>
        {req.production && <span className="rounded bg-red-100 px-1.5 text-[11px] font-medium text-red-700 dark:bg-red-900/40 dark:text-red-300">produzione</span>}
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Chiudi (Esc)" onClick={closeAiPanel}>
          <X className="size-4" />
        </button>
      </header>
      {req.contextLabel && (
        <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1 text-[11px] text-zinc-500 dark:border-zinc-800">
          <span className="min-w-0 flex-1 truncate" title="Cosa viene mandato all'Assistente insieme alla richiesta">
            Contesto: {useContext ? req.contextLabel : <s>{req.contextLabel}</s>}
            {ctx.current?.truncated && useContext ? " (troncato)" : ""}
          </span>
          {req.contextOptional && (
            <button className="text-sky-600 hover:underline" disabled={running} onClick={() => setUseContext(!useContext)}>
              {useContext ? "Togli" : "Rimetti"}
            </button>
          )}
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-auto px-3 py-2 select-text">
        {turns.map((t, i) => (
          <div key={i} className="mb-3">
            {t.question && (i > 0 || req.task === "ask") && <div className="mb-1 rounded bg-violet-50 px-2 py-1 text-xs dark:bg-violet-950/40">{t.question}</div>}
            {t.text ? (
              req.raw ? (
                <pre className={`overflow-auto rounded-md bg-zinc-100 p-2.5 font-mono text-xs whitespace-pre select-text dark:bg-zinc-950 ${req.production ? "ring-1 ring-red-400" : ""}`}>{t.text}</pre>
              ) : (
                <Markdown source={t.text} ctx={md} />
              )
            ) : t.status === "running" ? <p className="flex items-center gap-2 text-zinc-500"><Loader2 className="size-3.5 animate-spin" /> L'Assistente sta pensando…</p> : null}
            {t.status === "error" && <p className={`mt-1 text-xs ${t.error === "Annullato" ? "text-zinc-500" : "text-red-600"}`}>{t.error}</p>}
          </div>
        ))}
        <div ref={bottom} />
      </div>
      <footer className="space-y-1.5 border-t border-zinc-200 p-2 dark:border-zinc-800">
        <div className="flex items-center gap-1.5 text-xs">
          {running ? (
            <button className="btn px-2 py-0.5 text-xs" onClick={() => run.current?.cancel()} title="Ferma la risposta (Esc)">
              <Square className="size-3" /> Annulla
            </button>
          ) : turns.length > 0 && (
            <button className="btn px-2 py-0.5 text-xs" onClick={() => void ask(turns[0]?.question ?? req.question, [])} title="Chiedi di nuovo da capo">
              <RotateCcw className="size-3" /> Riprova
            </button>
          )}
          {last?.status === "done" && (
            <button className="btn px-2 py-0.5 text-xs" onClick={() => void clipboardWrite(last.text).then(() => notify("Risposta copiata"))}>
              <Copy className="size-3" /> Copia
            </button>
          )}
          {last?.status === "done" && req.insert && (req.raw || !/```/.test(last.text)) && (
            <button className="btn btn-primary px-2 py-0.5 text-xs" onClick={() => void insert(req.raw ? last.text : last.text.trim())}>
              <Check className="size-3" /> {req.insert.label}
            </button>
          )}
          <span className="flex-1" />
          <span className="text-[11px] text-zinc-400">Assistente (Claude Code del Mac) · non esegue nulla</span>
        </div>
        <input
          className="field w-full text-xs"
          placeholder={turns.length ? "Chiedi ancora… (↩)" : "Fai una domanda… (↩)"}
          autoFocus={waiting}
          value={follow}
          disabled={running}
          onChange={(e) => setFollow(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && follow.trim()) {
              const q = follow.trim();
              setFollow("");
              void ask(q, turns.length ? turns : []);
            }
          }}
        />
      </footer>
    </aside>
  );
}
