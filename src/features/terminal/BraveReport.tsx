/**
 * «Rapporto d'intervento» of brave mode: from this Mac's log, the latest intervention on a
 * server (sudo on and off, every command with approval and exit code) plus the summary the
 * agent wrote with `intervention_summary`, editable. Copied or saved as Markdown.
 */
import { invoke } from "@tauri-apps/api/core";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Bot, Copy, FileDown, Loader2, RefreshCw, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { braveApi, toAppError, type BraveReport as Report } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { Markdown } from "../help/Markdown";
import { notify } from "../../lib/notify";

const PERIODS: [number | null, string][] = [
  [null, "Ultimo intervento"],
  [24, "Ultime 24 ore"],
  [24 * 7, "Ultimi 7 giorni"],
];
const ASK = "Scrivi il riassunto dell'intervento per il cliente con lo strumento intervention_summary di Skipper.";

/** The whole report: title, summary (as edited), body. */
export function reportMarkdown(r: Report, summary: string): string {
  const day = r.from ? new Date(r.from).toLocaleDateString("it", { day: "2-digit", month: "2-digit", year: "numeric" }) : "";
  const [head, rest] = r.body.includes("\n## ") ? [r.body.slice(0, r.body.indexOf("\n## ")), r.body.slice(r.body.indexOf("\n## "))] : [r.body, ""];
  const sum = summary.trim() ? `\n## Riassunto\n\n${summary.trim()}\n` : "";
  return `# Rapporto d'intervento · ${r.serverName}${day ? ` · ${day}` : ""}\n\n${head.trimEnd()}\n${sum}${rest}`;
}

export function BraveReportDialog({ serverId, onClose }: { serverId: string; onClose: () => void }) {
  const [hours, setHours] = useState<number | null>(null);
  const [r, setR] = useState<Report | null>(null);
  const [summary, setSummary] = useState("");
  const [busy, setBusy] = useState(true);
  const pane = usePaneSize("braveReportSummary", { axis: "y", def: 140, min: 60, max: 600 });

  const load = useCallback(
    async (keepSummary: boolean) => {
      setBusy(true);
      try {
        const x = await braveApi.report(serverId, hours);
        setR(x);
        setSummary((s) => (keepSummary && s.trim() ? s : (x.summary ?? "")));
      } catch (e) {
        notify(toAppError(e).message, "err");
      } finally {
        setBusy(false);
      }
    },
    [serverId, hours],
  );
  useEffect(() => void load(false), [load]);
  const md = useMemo(() => (r ? reportMarkdown(r, summary) : ""), [r, summary]);

  const copy = async (text: string, what: string) => {
    try {
      await navigator.clipboard.writeText(text);
      notify(`${what} negli appunti`);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  const saveMd = async () => {
    if (!r) return;
    const day = (r.from ?? new Date().toISOString()).slice(0, 10);
    const path = await saveDialog({ title: "Salva il rapporto d'intervento", defaultPath: `rapporto_${r.serverName.replace(/[^\w.-]+/g, "-")}_${day}.md`, filters: [{ name: "Markdown", extensions: ["md"] }] });
    if (!path) return;
    try {
      await invoke("save_local_text", { path, text: md });
      notify(`Salvato ${path}`);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };

  return (
    <div className="anim-fade fixed inset-0 z-[60] flex items-center justify-center bg-black/50" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div role="dialog" aria-label="Rapporto d'intervento" className="anim-pop flex h-[88vh] w-[900px] max-w-[calc(100vw-32px)] flex-col rounded-lg border border-zinc-200 bg-white shadow-xl dark:border-zinc-800 dark:bg-zinc-900">
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <div className="min-w-0 flex-1">
            <div className="font-semibold">Rapporto d'intervento{r ? ` · ${r.serverName}` : ""}</div>
            <div className="text-xs text-zinc-500">Dal registro di questo Mac: sudo senza password, comandi, approvazioni e il riassunto dell'agente</div>
          </div>
          <select className="field w-auto py-1 text-xs" value={hours ?? ""} onChange={(e) => setHours(e.target.value ? Number(e.target.value) : null)}>
            {PERIODS.map(([h, l]) => (
              <option key={l} value={h ?? ""}>
                {l}
              </option>
            ))}
          </select>
          <button className="rounded p-1 hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={() => void load(true)} title="Ricarica (il riassunto che hai scritto resta)">
            <RefreshCw className={`size-4 ${busy ? "animate-spin" : ""}`} />
          </button>
          <button className="rounded p-1 hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={onClose} aria-label="Chiudi">
            <X className="size-4" />
          </button>
        </header>
        <div className="border-b border-zinc-200 px-5 pt-3 pb-2 dark:border-zinc-800">
          <div className="mb-1 flex items-center gap-2">
            <span className="label mb-0">Riassunto per il cliente</span>
            {r?.summary && summary.trim() === r.summary.trim() && <span className="rounded bg-violet-500/15 px-1 text-[10px] text-violet-700 dark:text-violet-300">scritto dall'agente</span>}
            <button className="ml-auto flex items-center gap-1 text-xs text-sky-600 hover:underline" onClick={() => void copy(ASK, "Richiesta per l'agente")} title="Copia la frase da incollare in Claude Code, poi premi Ricarica">
              <Bot className="size-3.5" /> Chiedi il riassunto all'agente
            </button>
          </div>
          <div className="relative" style={{ height: pane.size }}>
            <textarea className="field h-full resize-none text-sm" value={summary} onChange={(e) => setSummary(e.target.value)} placeholder="Il problema, la causa, cosa è stato cambiato, come è stato verificato, cosa resta da fare…" />
            {pane.handle}
          </div>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4 text-sm select-text">
          {r ? <Markdown source={md} ctx={{ image: () => undefined, link: (href) => /^https?:\/\//.test(href) && void openUrl(href) }} /> : busy ? <Loader2 className="size-4 animate-spin" /> : null}
        </div>
        <footer className="flex items-center gap-2 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <span className="flex-1 text-xs text-zinc-500">{r ? `${r.commands} comandi` : ""}</span>
          <button className="btn" onClick={() => void copy(md, "Rapporto")} disabled={!r}>
            <Copy className="size-4" /> Copia
          </button>
          <button className="btn btn-primary" onClick={() => void saveMd()} disabled={!r}>
            <FileDown className="size-4" /> Salva .md
          </button>
        </footer>
      </div>
    </div>
  );
}
