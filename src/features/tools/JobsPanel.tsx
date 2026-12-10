import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useFloatSide } from "../../lib/webpages";
import { AlertTriangle, CheckCircle2, FolderOpen, Info, Loader2, X, XCircle } from "lucide-react";
import { useEffect, useState } from "react";
import { cancelJob, dismissJob, fmtSize, useJobs, type Job } from "../../lib/jobs";
import { dismissNote, useNotes, type Note } from "../../lib/notify";

function fmtTime(ms: number) {
  const s = Math.round(ms / 1000);
  return s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${s % 60}s`;
}

function counter(j: Job) {
  const main = j.unit === "rows" ? `${j.rows.toLocaleString("it")} righe` : fmtSize(j.bytes);
  const total = j.total != null ? ` di ${j.unit === "rows" ? j.total.toLocaleString("it") : fmtSize(j.total)}` : "";
  return `${main}${total}`;
}

function JobRow({ j }: { j: Job }) {
  const [showWarn, setShowWarn] = useState(false);
  const [hover, setHover] = useState(false);
  // Completed jobs with nothing left to look at (no warnings, no file to reveal) go away by themselves after 5s; hovering keeps them.
  const autoClose = j.status === "done" && !j.warnings && !j.path && !hover;
  useEffect(() => {
    if (!autoClose) return;
    const t = setTimeout(() => dismissJob(j.id), 5000);
    return () => clearTimeout(t);
  }, [autoClose, j.id]);
  const done = j.unit === "rows" ? j.rows : j.bytes;
  const pct = j.total ? Math.min(100, (done / j.total) * 100) : null;
  return (
    <div className="border-b border-zinc-200 px-3 py-2 last:border-0 dark:border-zinc-800" onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}>
      <div className="flex items-center gap-2">
        {j.status === "running" && <Loader2 className="size-4 shrink-0 animate-spin text-sky-600" />}
        {j.status === "done" && <CheckCircle2 className="size-4 shrink-0 text-emerald-600" />}
        {(j.status === "failed" || j.status === "cancelled") && <XCircle className="size-4 shrink-0 text-red-600" />}
        <span className="min-w-0 flex-1 truncate font-medium" title={j.title}>
          {j.title}
        </span>
        {j.status === "running" ? (
          <button className="btn btn-danger px-1.5 py-0.5 text-xs" onClick={() => cancelJob(j.id)}>
            Annulla
          </button>
        ) : (
          <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => dismissJob(j.id)} title="Chiudi">
            <X className="size-3.5" />
          </button>
        )}
      </div>
      {j.status === "running" && pct != null && (
        <div className="mt-1.5 h-1.5 overflow-hidden rounded bg-zinc-200 dark:bg-zinc-800">
          <div className="h-full bg-sky-600 transition-[width]" style={{ width: `${pct}%` }} />
        </div>
      )}
      <div className="mt-1 flex items-center gap-2 text-xs text-zinc-500">
        <span>
          {counter(j)} · {fmtTime(j.elapsedMs)}
        </span>
        {j.status === "done" && j.path && (
          <button className="ml-auto flex items-center gap-1 text-sky-600 hover:underline" onClick={() => revealItemInDir(j.path!)}>
            <FolderOpen className="size-3.5" /> Mostra
          </button>
        )}
        {j.status === "done" && j.warnings && (
          <button className="text-amber-600 hover:underline" onClick={() => setShowWarn(!showWarn)}>
            avvisi
          </button>
        )}
      </div>
      {j.error && <pre className="mt-1 max-h-32 overflow-auto text-xs whitespace-pre-wrap text-red-700 select-text dark:text-red-400">{j.error}</pre>}
      {showWarn && <pre className="mt-1 max-h-32 overflow-auto text-xs whitespace-pre-wrap text-amber-700 select-text">{j.warnings}</pre>}
    </div>
  );
}

const NOTE_ICON = {
  ok: <CheckCircle2 className="size-4 shrink-0 text-emerald-600" />,
  info: <Info className="size-4 shrink-0 text-sky-600" />,
  warn: <AlertTriangle className="size-4 shrink-0 text-amber-600" />,
  err: <XCircle className="size-4 shrink-0 text-red-600" />,
};

function NoteRow({ n }: { n: Note }) {
  const [hover, setHover] = useState(false);
  const autoClose = !n.sticky && !hover;
  useEffect(() => {
    if (!autoClose) return;
    const t = setTimeout(() => dismissNote(n.id), n.ms ?? (n.tone === "warn" ? 10_000 : 5000));
    return () => clearTimeout(t);
  }, [autoClose, n.id, n.tone, n.ms]);
  return (
    <div className="flex items-start gap-2 border-b border-zinc-200 px-3 py-2 last:border-0 dark:border-zinc-800" role={n.tone === "err" ? "alert" : "status"} onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}>
      <span className="mt-0.5">{NOTE_ICON[n.tone]}</span>
      <span className={`max-h-40 min-w-0 flex-1 overflow-auto break-words whitespace-pre-wrap select-text ${n.tone === "err" ? "text-red-700 dark:text-red-400" : ""}`}>{n.text}</span>
      {n.action && (
        <button
          className="shrink-0 rounded px-1.5 py-0.5 text-xs font-medium text-sky-700 hover:bg-sky-100 dark:text-sky-400 dark:hover:bg-sky-950"
          onClick={() => {
            n.action!.run();
            dismissNote(n.id);
          }}
        >
          {n.action.label}
        </button>
      )}
      <button className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={() => dismissNote(n.id)} title="Chiudi">
        <X className="size-3.5" />
      </button>
    </div>
  );
}

/** Floating stack, bottom right: app messages (lib/notify) and dumps/restores/exports/copies/transfers with progress. */
export function JobsPanel() {
  const jobs = useJobs();
  const notes = useNotes();
  // A web page in the bottom-right corner (side by side on the right) would cover the messages.
  const place = useFloatSide(400, 200, 200);
  if (!jobs.length && !notes.length) return null;
  // Above modals (z-50): a message raised from a dialog must not end up behind its overlay.
  return (
    // data-overlay-ignore: a message does not hide a web page (it would flicker at every notice),
    // unless there is no free corner for it.
    <div
      data-overlay-ignore={place.side === "over" ? undefined : ""}
      style={place.side === "left" ? { width: place.width } : undefined}
      className={`anim-pop fixed ${place.side === "left" ? "left-4" : "right-4 w-96"} bottom-4 z-[60] max-h-[60vh] overflow-auto rounded-lg border border-zinc-200 bg-white text-sm shadow-xl dark:border-zinc-800 dark:bg-zinc-900`}>
      {notes.map((n) => (
        <NoteRow key={n.id} n={n} />
      ))}
      {jobs.map((j) => (
        <JobRow key={j.id} j={j} />
      ))}
    </div>
  );
}
