/** An advisory of the Host analyses: what is wrong, why, and a command typed into a terminal (never run). */
import { AlertTriangle, Copy, Info, SquareTerminal } from "lucide-react";
import type { ProcAdvisory } from "../../lib/api";

export function Advice({ a, onType, onCopy }: { a: ProcAdvisory; onType: (c: string) => void; onCopy: (c: string) => void }) {
  const warn = a.risk === "attenzione";
  return (
    <div className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900">
      <div className="flex items-start gap-1.5 font-semibold">
        {warn ? <AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-amber-600" /> : <Info className="mt-0.5 size-3.5 shrink-0 text-sky-600" />}
        {a.label}
      </div>
      <p className="mt-0.5 text-zinc-500">{a.detail}</p>
      {a.command && (
        <div className="mt-1 flex items-center gap-1.5">
          <code className="min-w-0 flex-1 truncate rounded bg-zinc-100 px-1.5 py-0.5 font-mono dark:bg-zinc-800" title={a.command}>
            {a.command}
          </code>
          <button className="btn px-1.5 py-0.5" onClick={() => onType(a.command!)} title="Scrivi nel terminale: si apre con il comando scritto ma non eseguito">
            <SquareTerminal className="size-3.5" />
          </button>
          <button className="btn px-1.5 py-0.5" onClick={() => onCopy(a.command!)} title="Copia il comando">
            <Copy className="size-3.5" />
          </button>
        </div>
      )}
    </div>
  );
}

