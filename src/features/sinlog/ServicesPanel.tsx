/**
 * «Diagnosi dei servizi» (the «Servizi in errore» tile of Host): every unit in error and every
 * service that keeps restarting, why it stopped in words, its last log lines and the processes
 * killed for lack of memory. Actions are the usual ones of the services (sudo, confirmation).
 */
import { Bot, ChevronDown, ChevronRight, Cpu, FileText, Loader2, RefreshCw, RotateCcw, RotateCw, Stethoscope, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { errMsg, sinlogApi, type ConnectionConfig, type ServiceAction, type ServicesDiag } from "../../lib/api";
import { navigate } from "../../lib/nav";
import { notify } from "../../lib/notify";
import { HelpButton } from "../help/HelpButton";
import { openInvestigation } from "../agents/InvestigationDialog";
import { Advice } from "./Advice";
import { STATE_COLORS } from "./ServerView";

type Unit = ServicesDiag["units"][number];

export function ServicesPanel({
  conn,
  onClose,
  onLog,
  onAction,
  busy,
  onProcs,
  reloadKey = 0,
}: {
  conn: ConnectionConfig;
  onClose: () => void;
  onLog: (unit: string) => void;
  onAction: (u: Unit, action: ServiceAction) => void;
  busy: string | null;
  onProcs: () => void;
  /** Changes after an action on a service: read again. */
  reloadKey?: number;
}) {
  const [d, setD] = useState<ServicesDiag | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [open, setOpen] = useState<Set<string>>(new Set());

  const load = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const r = await sinlogApi.servicesDiagnosis(conn.id);
      setD(r);
      setOpen((o) => (o.size ? o : new Set(r.units.slice(0, 1).map((u) => u.unit))));
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  }, [conn.id]);
  useEffect(() => void load(), [load, reloadKey]);

  const typeCommand = (command: string) => {
    navigate({ type: "terminal", connId: conn.id, command, typeOnly: true });
    notify("Comando scritto nel terminale: controllalo e premi Invio per eseguirlo.", "info");
  };
  const copy = (text: string) => void navigator.clipboard.writeText(text).then(() => notify("Copiato negli appunti."));
  const toggle = (u: string) => setOpen((s) => (s.has(u) ? new Set([...s].filter((x) => x !== u)) : new Set([...s, u])));

  const brief = (units: Unit[]) =>
    units
      .map((u) => `## ${u.unit} (${u.active}/${u.sub}, esito ${u.result || "?"}, riavvii ${u.restarts}${u.since ? `, dal ${u.since}` : ""})\n${u.why}${u.ooms.length ? `\nUcciso per memoria esaurita ${u.ooms.length} volte (ultima ${u.ooms[0].when}).` : ""}\nUltime righe del log:\n${u.log.slice(-20).join("\n")}`)
      .join("\n\n");
  const askAgent = (u?: Unit) => {
    if (!d) return;
    const units = u ? [u] : d.units;
    const ooms = d.ooms.length ? `\n\nProcessi uccisi per memoria esaurita negli ultimi 7 giorni:\n${d.ooms.slice(0, 20).map((o) => `- ${o.when} ${o.process}${o.unit ? ` (${o.unit})` : ""}`).join("\n")}` : "";
    openInvestigation({
      serverId: conn.serverId || conn.id,
      title: u ? `Servizio ${u.unit} su ${conn.name}` : `Servizi in errore su ${conn.name}`,
      text: `Obiettivo: capire perché ${u ? `il servizio ${u.unit} si è fermato o si riavvia` : "questi servizi sono in errore o si riavviano"} e proporre la correzione, un passo alla volta con il rischio. Leggi log, file dell'unità e configurazioni. Non riavviare, fermare o modificare niente senza la mia conferma esplicita.\n\n${brief(units)}${u ? "" : ooms}`,
    });
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
        <Stethoscope className="size-4 text-sky-600" />
        <span className="font-semibold">Diagnosi dei servizi</span>
        {d && (
          <span className="text-zinc-500">
            {d.units.filter((u) => u.problem === "failed").length} in errore · {d.units.filter((u) => u.problem === "loop").length} in loop · {d.ooms.length} uccisi per memoria in 7 giorni
          </span>
        )}
        <div className="flex-1" />
        <button className="btn px-2 py-0.5 text-xs" onClick={() => askAgent()} disabled={!d?.units.length} title="Nuova indagine con tutte le unità in errore: l'agente analizza e propone, tu confermi">
          <Bot className="size-3.5" /> Indaga con un agente
        </button>
        <button className="btn px-2 py-0.5" onClick={() => void load()} title="Leggi di nuovo">
          <RefreshCw className={`size-3.5 ${loading ? "animate-spin" : ""}`} />
        </button>
        <HelpButton topic="sistema-e-servizi#diagnosi-dei-servizi" />
        <button className="btn px-1.5 py-0.5" onClick={onClose} title="Chiudi">
          <X className="size-3.5" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto p-3 text-xs">
        {error && <p className="mb-2 bg-red-50 px-2 py-1 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
        {!d && loading && (
          <p className="flex items-center gap-1.5 text-zinc-500">
            <Loader2 className="size-3.5 animate-spin" /> Lettura dei servizi…
          </p>
        )}
        {d && (
          <>
            {d.advisories.length > 0 && (
              <div className="mb-3 grid gap-2 lg:grid-cols-2">
                {d.advisories.map((a) => (
                  <Advice key={a.id} a={a} onType={typeCommand} onCopy={copy} />
                ))}
              </div>
            )}
            {d.units.length === 0 && <p className="mb-3 text-emerald-700 dark:text-emerald-400">Nessuna unità in errore e nessun servizio che si riavvia di continuo.</p>}
            <div className="flex flex-col gap-2">
              {d.units.map((u) => {
                const isOpen = open.has(u.unit);
                const service = u.unit.endsWith(".service");
                return (
                  <div key={u.unit} className="rounded-lg border border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
                    <div className="flex flex-wrap items-center gap-2 px-3 py-1.5">
                      <button className="flex items-center gap-1 font-mono font-semibold" onClick={() => toggle(u.unit)}>
                        {isOpen ? <ChevronDown className="size-3.5 text-zinc-400" /> : <ChevronRight className="size-3.5 text-zinc-400" />}
                        {u.unit}
                      </button>
                      <span className={`rounded px-1.5 py-0.5 text-[11px] font-semibold ${STATE_COLORS[u.active] ?? STATE_COLORS.inactive}`}>
                        {u.active} · {u.sub}
                      </span>
                      {u.problem === "loop" && <span className="rounded bg-amber-100 px-1.5 py-0.5 text-[11px] font-semibold text-amber-800 dark:bg-amber-950 dark:text-amber-300">si riavvia</span>}
                      {u.ooms.length > 0 && <span className="rounded bg-red-100 px-1.5 py-0.5 text-[11px] font-semibold text-red-800 dark:bg-red-950 dark:text-red-300">memoria esaurita ×{u.ooms.length}</span>}
                      <span className="text-zinc-500">{u.description}</span>
                      <div className="flex-1" />
                      {u.since && <span className="text-zinc-500">dal {u.since}</span>}
                      {u.restarts > 0 && <span className="text-amber-600">{u.restarts} riavvii</span>}
                    </div>
                    <p className={`px-3 pb-1.5 ${u.problem === "failed" ? "text-red-700 dark:text-red-400" : "text-amber-700 dark:text-amber-400"}`}>
                      {u.why || "Nessun motivo registrato da systemd: guarda il log."}
                      {u.triggeredBy && <span className="text-zinc-500"> Lo avvia {u.triggeredBy}.</span>}
                    </p>
                    <div className="flex flex-wrap items-center gap-1.5 px-3 pb-2">
                      {service && (
                        <button className="btn px-2 py-0.5 text-xs" onClick={() => onLog(u.unit)} title="journalctl -f del servizio, nel pannello in basso">
                          <FileText className="size-3.5" /> Log in tempo reale
                        </button>
                      )}
                      <button className="btn px-2 py-0.5 text-xs" disabled={!!busy} onClick={() => onAction(u, u.active === "failed" ? "start" : "restart")} title={`systemctl ${u.active === "failed" ? "start" : "restart"} (con sudo, chiede conferma)`}>
                        {busy?.startsWith(`${u.unit}:`) ? <Loader2 className="size-3.5 animate-spin" /> : <RotateCw className="size-3.5" />} {u.active === "failed" ? "Avvia" : "Riavvia"}
                      </button>
                      {u.active === "failed" && (
                        <button className="btn px-2 py-0.5 text-xs" disabled={!!busy} onClick={() => onAction(u, "reset-failed")} title="systemctl reset-failed: toglie lo stato di errore e azzera il limite dei riavvii (con sudo)">
                          <RotateCcw className="size-3.5" /> Azzera errore
                        </button>
                      )}
                      {u.ooms.length > 0 && (
                        <button className="btn px-2 py-0.5 text-xs" onClick={onProcs} title="Chi usa la memoria adesso">
                          <Cpu className="size-3.5" /> CPU e memoria
                        </button>
                      )}
                      <button className="btn px-2 py-0.5 text-xs" onClick={() => askAgent(u)} title="Nuova indagine su questa unità">
                        <Bot className="size-3.5" /> Indaga con un agente
                      </button>
                    </div>
                    {isOpen && (
                      <pre className="max-h-64 overflow-auto border-t border-zinc-100 px-3 py-1.5 font-mono text-[11px] whitespace-pre-wrap text-zinc-600 select-text dark:border-zinc-800 dark:text-zinc-400">
                        {u.log.length ? u.log.join("\n") : d.journal ? "Nessuna riga nel journal." : "Journal non leggibile dall'utente SSH."}
                      </pre>
                    )}
                  </div>
                );
              })}
              {d.more > 0 && <p className="text-zinc-500">… e altre {d.more} unità: risolvi queste e aggiorna.</p>}
            </div>
            {d.ooms.length > 0 && (
              <>
                <h4 className="mt-3 mb-1 font-semibold">Processi uccisi per memoria esaurita (7 giorni)</h4>
                <table className="w-full text-left">
                  <tbody>
                    {d.ooms.slice(0, 30).map((o, i) => (
                      <tr key={`${o.when}-${o.pid}-${i}`} className="border-t border-zinc-100 dark:border-zinc-800">
                        <td className="w-40 py-0.5 pr-2 font-mono whitespace-nowrap">{o.when}</td>
                        <td className="py-0.5 pr-2 font-mono">{o.process}</td>
                        <td className="py-0.5 pr-2 text-zinc-500">{o.unit ?? ""}</td>
                        <td className="py-0.5 text-right font-mono text-zinc-500">{o.pid ?? ""}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </>
            )}
          </>
        )}
      </div>
    </div>
  );
}
