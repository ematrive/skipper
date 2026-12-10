/**
 * «Riepilogo a fine giornata» of the Ore lavorate in the window (the Mac's notification comes
 * from the backend, src-tauri/src/worklog/reminder.rs): a card top right with «Registra con
 * l'Assistente» (the chat proposes today's hours) and «Rimanda». Always mounted.
 */
import { listen } from "@tauri-apps/api/event";
import { Clock, Sparkles, X } from "lucide-react";
import { useEffect, useState } from "react";
import { worklogApi, type WorklogSummary } from "../../lib/api";
import { notifyError } from "../../lib/notify";
import { openChat } from "../ai/chatStore";

const hours = (min: number) => (min < 60 ? `${min} min` : min % 60 ? `${Math.floor(min / 60)} h ${String(min % 60).padStart(2, "0")}` : `${min / 60} h`);

export function WorklogReminder() {
  const [s, setS] = useState<WorklogSummary | null>(null);
  useEffect(() => {
    const un = listen<WorklogSummary>("worklog:reminder", (e) => setS(e.payload));
    return () => void un.then((f) => f()).catch(() => {});
  }, []);
  if (!s) return null;
  const snooze = (minutes: number) => {
    setS(null);
    void worklogApi.snooze(minutes).catch((e) => notifyError(e, "Non rimandato"));
  };
  return (
    <div className="pointer-events-none fixed right-4 bottom-12 z-50 w-80">
      <div className="pointer-events-auto rounded-lg border border-violet-300 bg-white p-3 shadow-lg dark:border-violet-800 dark:bg-zinc-900">
        <div className="flex items-start gap-2">
          <Sparkles className="mt-0.5 size-4 shrink-0 text-violet-600" />
          <div className="min-w-0 flex-1">
            <div className="text-xs font-medium tracking-wide text-violet-600 uppercase">Ore lavorate</div>
            <div className="font-medium">
              Oggi {hours(s.minutes)} da registrare su {s.projects} {s.projects === 1 ? "progetto" : "progetti"}
            </div>
            {s.unassigned > 0 && <div className="text-xs text-zinc-500">{hours(s.unassigned)} non attribuite (riunioni, lavoro senza Claude Code)</div>}
          </div>
          <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Chiudi (fino a domani)" onClick={() => setS(null)}>
            <X className="size-3.5" />
          </button>
        </div>
        <div className="mt-2 flex flex-wrap items-center gap-1 text-xs">
          <button
            className="btn btn-primary px-2 py-0.5 text-xs"
            onClick={() => {
              setS(null);
              openChat("Proponimi le ore lavorate di oggi da registrare");
            }}
          >
            Registra con l'Assistente
          </button>
          <Clock className="ml-1 size-3.5 text-zinc-400" />
          <button className="btn px-2 py-0.5 text-xs" onClick={() => snooze(30)}>
            30 min
          </button>
          <button className="btn px-2 py-0.5 text-xs" onClick={() => snooze(60)}>
            1 ora
          </button>
        </div>
      </div>
    </div>
  );
}
