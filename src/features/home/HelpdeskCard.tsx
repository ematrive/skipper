/** Home: the helpdesk requests (waiting, taken, solved, set aside) of the last days. */
import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink, Inbox, RefreshCw } from "lucide-react";
import { useState } from "react";
import { helpdeskApi, type HelpRequest } from "../../lib/api";
import { gmailSearch, useHelpdesk } from "../../lib/helpdesk";
import { openAssistance } from "../../lib/assistance";
import { ago } from "../../lib/newsText";
import { openInvestigation } from "../agents/InvestigationDialog";
import { changeRequest, mergeRequest, takeRequest } from "../helpdesk/HelpdeskPills";

const STATUS: Record<HelpRequest["status"], string> = { attesa: "in attesa", presa: "presa", scartata: "non è assistenza", risolta: "risolta", unita: "unita" };
/** Taken and solved ones stay here for a week; the waiting ones until someone takes them. */
const RECENT_MS = 7 * 86_400_000;

export function HelpdeskCard() {
  const list = useHelpdesk().filter((r) => r.status !== "unita");
  const [other, setOther] = useState(false);
  const now = Date.now();
  const support = list.filter((r) => r.support && r.status !== "scartata");
  const shown = support.filter((r) => r.status === "attesa" || (r.status === "presa" && !r.investigation) || now - Date.parse(r.updatedAt) < RECENT_MS);
  const aside = list.filter((r) => !r.support || r.status === "scartata").filter((r) => now - Date.parse(r.received) < RECENT_MS);
  if (!shown.length && !aside.length) return null;
  const rows = other ? aside : shown;
  const waiting = support.filter((r) => r.status === "attesa").length;
  return (
    <section className="rounded-lg border border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900" data-home-helpdesk>
      <header className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs font-semibold tracking-wide text-zinc-500 uppercase dark:border-zinc-800">
        <Inbox className="size-3.5" /> Richieste di assistenza
        {waiting > 0 && (
          <button className="rounded-full bg-violet-600 px-1.5 text-[10px] text-white normal-case hover:bg-violet-700" onClick={() => openAssistance({ kind: "req", status: "attesa", period: 0 })} title="Apri Assistenza con le sole richieste in attesa">
            {waiting} in attesa
          </button>
        )}
        <div className="flex-1" />
        <button className="font-medium normal-case hover:underline" onClick={() => openAssistance()} title="Tutte le indagini e le richieste, con i filtri">
          Tutte…
        </button>
        <button className="font-medium normal-case hover:underline" onClick={() => setOther(!other)} title="Le mail a helpdesk che Claude non ha considerato assistenza, o scartate a mano">
          {other ? "Richieste" : `Non assistenza (${aside.length})`}
        </button>
        <button className="rounded p-0.5 hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={() => void helpdeskApi.check()} title="Controlla adesso la posta di helpdesk">
          <RefreshCw className="size-3.5" />
        </button>
      </header>
      {rows.length ? (
        <ul className="p-1">
          {rows.map((r) => (
            <li key={r.id} className="flex items-baseline gap-2 rounded px-2 py-1 hover:bg-zinc-50 dark:hover:bg-zinc-800/40" title={`${r.from} (${r.fromDomain}) · ${r.subject}${r.summary ? `\n${r.summary}` : ""}`}>
              <span className="min-w-0 flex-1 truncate">
                {r.urgent && r.status === "attesa" && <span className="mr-1 font-semibold text-red-600">urgente</span>}
                <b>{r.serverName || r.fromDomain}</b>: {r.title}
                {r.status === "risolta" && r.closingReply && <span className="text-zinc-500"> · il cliente ha risposto: «{r.closingReply}»</span>}
              </span>
              <span className="shrink-0 text-xs text-zinc-500">
                {STATUS[r.status]}
                {r.status === "presa" || r.status === "risolta" ? (r.takenBy ? ` da ${r.takenBy}` : "") : ""}
                {r.status === "scartata" && r.dismissedBy ? ` per ${r.dismissedBy}` : ""} · {ago(r.received)}
              </span>
              {r.status === "attesa" && (
                <button className="shrink-0 text-xs text-sky-600 hover:underline" onClick={() => void takeRequest(r)}>
                  La prendo io
                </button>
              )}
              {(r.status === "presa" || r.status === "risolta" || !!r.investigation) && (
                <button className="shrink-0 text-xs text-sky-600 hover:underline" onClick={() => openInvestigation(r.investigation ? { id: r.investigation } : { request: r })} title={r.investigation ? "Apri l'indagine" : "Avvia l'indagine su questa richiesta"}>
                  Indagine
                </button>
              )}
              {r.status === "risolta" && r.closingReply && (
                <button className="shrink-0 text-xs text-sky-600 hover:underline" onClick={() => void changeRequest(r, "restore", "Rimessa in attesa per tutti")} title="Claude ha preso la risposta del cliente per un ringraziamento: se chiede altro, rimettila in attesa">
                  Rimetti in attesa
                </button>
              )}
              {r.status === "presa" && !r.investigation && (
                <button className="shrink-0 text-xs text-sky-600 hover:underline" onClick={() => void changeRequest(r, "release")} title="Torna in attesa per tutti">
                  Lascia
                </button>
              )}
              {(r.status === "scartata" || !r.support) && (
                <button className="shrink-0 text-xs text-sky-600 hover:underline" onClick={() => void changeRequest(r, "restore", "Rimessa in attesa per tutti")}>
                  È assistenza
                </button>
              )}
              {!r.investigation && (
                <button className="shrink-0 text-xs text-sky-600 hover:underline" onClick={() => void mergeRequest(r, list)} title="Il cliente ha riscritto (per esempio con l'allegato dimenticato): questa mail va in un'altra richiesta">
                  Unisci a…
                </button>
              )}
              <button className="shrink-0 text-zinc-400 hover:text-sky-600" onClick={() => void openUrl(gmailSearch(r))} title="Apri in Gmail">
                <ExternalLink className="size-3.5" />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="px-3 py-2 text-sm text-zinc-500">{other ? "Nessuna mail scartata negli ultimi 7 giorni." : "Nessuna richiesta in attesa."}</p>
      )}
    </section>
  );
}
