/**
 * Parts of «Prompt» (PromptsPane): the review of «Sistema» (Claude's rewrite shown as changes from
 * the draft, each block can be put back), the «Analisi» list and the rules repeated across the
 * project's prompts, to move to its CLAUDE.md.
 */
import { unifiedMergeView } from "@codemirror/merge";
import type { Extension } from "@codemirror/state";
import { BookPlus, Check, Loader2, SearchCheck, X } from "lucide-react";
import type { Issue } from "../../lib/promptAi";
import type { RepeatedRule } from "../../lib/promptCheck";
import { compareTheme } from "../files/Compare";

/** The rewrite as changes from `original`: only «↶ Tieni il mio» on each block (the proposal is the document). */
export function reviewMerge(original: string): Extension {
  return [
    compareTheme,
    unifiedMergeView({
      original,
      highlightChanges: true,
      gutter: true,
      syntaxHighlightDeletions: true,
      mergeControls: (type, action) => {
        const b = document.createElement("button");
        if (type === "accept") {
          b.style.display = "none";
          return b;
        }
        b.textContent = "↶ Tieni il mio";
        b.title = "Rimette questo blocco come l'avevi scritto";
        b.className = "cm-connector-revert";
        b.onmousedown = action;
        return b;
      },
    }),
  ];
}

const SEVERITY_TONE: Record<Issue["gravita"], string> = {
  alta: "text-red-700 dark:text-red-400",
  media: "text-amber-700 dark:text-amber-400",
  bassa: "text-zinc-500",
};

/** «Analisi»: the problems found by Claude, the most serious first. */
export function AnalysisSection({ issues, busy, error, onShow, onAdd, onDrop, onClose }: { issues: Issue[]; busy: boolean; error: string | null; onShow: (i: Issue) => void; onAdd: (i: Issue) => void; onDrop: (i: Issue) => void; onClose: () => void }) {
  return (
    <section className="border-b border-zinc-200 p-3 dark:border-zinc-800" data-prompt-analysis>
      <div className="mb-1 flex items-center gap-2">
        <SearchCheck className="size-3.5 text-violet-600" />
        <span className="flex-1 text-xs font-semibold tracking-wide text-zinc-500 uppercase">Analisi</span>
        {busy && <Loader2 className="size-3.5 animate-spin text-zinc-400" />}
        <button className="rounded p-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Chiudi l'analisi" onClick={onClose}>
          <X className="size-3.5" />
        </button>
      </div>
      {error ? (
        <p className="text-xs text-red-600">{error}</p>
      ) : busy ? (
        <p className="text-xs text-zinc-500">Claude legge il prompt come lo leggerebbe l'agente…</p>
      ) : issues.length === 0 ? (
        <p className="text-xs text-zinc-500">Nessun problema trovato.</p>
      ) : (
        <ul className="flex flex-col gap-2">
          {issues.map((i) => (
            <li key={i.problema} className="rounded border border-zinc-200 p-2 text-xs dark:border-zinc-800">
              <button className="block w-full text-left" onClick={() => onShow(i)} title={i.citazione ? "Mostra il punto nel testo" : "Riguarda tutto il prompt"}>
                <span className={`font-medium ${SEVERITY_TONE[i.gravita]}`}>{i.gravita}</span> · {i.problema}
                {i.citazione && <span className="mt-0.5 block truncate text-zinc-500 italic">«{i.citazione}»</span>}
              </button>
              {i.proposta && <p className="mt-1 font-mono text-[11px] text-zinc-500">+ {i.proposta}</p>}
              <div className="mt-1 flex justify-end gap-1">
                {i.proposta && (
                  <button className="btn px-1.5 py-0.5 text-xs" title="Aggiunge la riga in fondo al prompt" onClick={() => onAdd(i)}>
                    <Check className="size-3.5" /> Aggiungi
                  </button>
                )}
                <button className="btn px-1.5 py-0.5 text-xs" title="Scarta" onClick={() => onDrop(i)}>
                  <X className="size-3.5" />
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** Rules said in several prompts of the project: they belong in its CLAUDE.md. */
export function RulesSection({ rules, busy, onAdd, onIgnore }: { rules: RepeatedRule[]; busy: boolean; onAdd: (r: RepeatedRule[]) => void; onIgnore: (r: RepeatedRule) => void }) {
  return (
    <section className="border-b border-zinc-200 p-3 dark:border-zinc-800" data-prompt-rules>
      <div className="mb-1 flex items-center gap-2">
        <BookPlus className="size-3.5 text-emerald-600" />
        <span className="flex-1 text-xs font-semibold tracking-wide text-zinc-500 uppercase">Regole ripetute</span>
        {rules.length > 1 && (
          <button className="text-xs text-sky-700 hover:underline disabled:opacity-40 dark:text-sky-400" disabled={busy} onClick={() => onAdd(rules)}>
            Tutte in CLAUDE.md
          </button>
        )}
      </div>
      <p className="mb-1.5 text-xs text-zinc-500">Le scrivi in più prompt: in CLAUDE.md Claude Code le legge da solo, ogni volta.</p>
      <ul className="flex flex-col gap-1.5">
        {rules.map((r) => (
          <li key={r.key} className="rounded border border-zinc-200 p-2 text-xs dark:border-zinc-800">
            <p>{r.text}</p>
            <div className="mt-1 flex items-center gap-1">
              <span className="flex-1 text-zinc-500">in {r.count} prompt</span>
              <button className="btn px-1.5 py-0.5 text-xs" disabled={busy} onClick={() => onAdd([r])} title="La aggiunge in fondo al CLAUDE.md del progetto, sotto «## Regole»">
                Aggiungi a CLAUDE.md
              </button>
              <button className="btn px-1.5 py-0.5 text-xs" onClick={() => onIgnore(r)} title="Non proporla più per questo progetto">
                Ignora
              </button>
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}
