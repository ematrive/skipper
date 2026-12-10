/**
 * «Sistema» (the Uptime tile of Host): restarts and how the previous boots ended, reboot needed,
 * kernel, pending updates, automatic updates and the clock, with advisories. One read, «Aggiorna»
 * reads again. Nothing is installed or restarted here: commands are typed into a terminal.
 */
import { Bot, Loader2, RefreshCw, ShieldCheck, X } from "lucide-react";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { errMsg, sinlogApi, type ConnectionConfig, type HostSystem } from "../../lib/api";
import { navigate } from "../../lib/nav";
import { notify } from "../../lib/notify";
import { HelpButton } from "../help/HelpButton";
import { openInvestigation } from "../agents/InvestigationDialog";
import { Advice } from "./Advice";

function uptime(s: number) {
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  return d ? `${d} giorni e ${h} ore` : `${h} ore e ${Math.floor((s % 3600) / 60)} minuti`;
}

function Box({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="rounded-lg border border-zinc-200 bg-white px-3 py-2 dark:border-zinc-800 dark:bg-zinc-900">
      <h4 className="mb-1 font-semibold">{title}</h4>
      {children}
    </section>
  );
}

const yesNo = (v: boolean | null, yes: string, no: string, unknown = "non si sa") => (v == null ? <span className="text-zinc-500">{unknown}</span> : v ? <span className="text-emerald-700 dark:text-emerald-400">{yes}</span> : <span className="text-amber-600">{no}</span>);

export function SystemPanel({ conn, onClose }: { conn: ConnectionConfig; onClose: () => void }) {
  const [info, setInfo] = useState<HostSystem | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [allUpdates, setAllUpdates] = useState(false);

  const load = useCallback(async () => {
    setBusy(true);
    setError("");
    try {
      setInfo(await sinlogApi.hostSystem(conn.id));
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  }, [conn.id]);
  useEffect(() => void load(), [load]);

  const typeCommand = (command: string) => {
    navigate({ type: "terminal", connId: conn.id, command, typeOnly: true });
    notify("Comando scritto nel terminale: controllalo e premi Invio per eseguirlo.", "info");
  };
  const copy = (text: string) => void navigator.clipboard.writeText(text).then(() => notify("Copiato negli appunti."));

  const brief = (s: HostSystem) => {
    const l = [`${s.os}, kernel ${s.kernel}${s.kernelNewest ? ` (installato ${s.kernelNewest})` : ""}, acceso da ${uptime(s.uptimeSecs)}${s.bootTime ? ` (dal ${s.bootTime})` : ""}.`];
    if (s.boots.length) l.push(`Avvii recenti: ${s.boots.map((b) => `${b.start}${b.clean === false ? " (finito senza spegnimento)" : ""}`).join(", ")}.`);
    l.push(`Riavvio necessario: ${s.rebootRequired ? `sì (${s.rebootPkgs.join(", ")})` : "no"}.`);
    if (s.updates) l.push(`Aggiornamenti in attesa: ${s.updates.length}, di sicurezza ${s.updates.filter((u) => u.security).length}: ${s.updates.slice(0, 40).map((u) => u.name).join(", ")}.`);
    l.push(`unattended-upgrades: ${s.unattended ?? "?"}; NTP sincronizzato: ${s.ntpSynced ?? "?"}.`);
    for (const a of s.advisories) l.push(`- ${a.label}: ${a.detail}`);
    return l.join("\n");
  };
  const askAgent = () => {
    if (!info) return;
    openInvestigation({
      serverId: conn.serverId || conn.id,
      title: `Sistema e aggiornamenti su ${conn.name}`,
      text: `Obiettivo: valutare lo stato del sistema (riavvii, aggiornamenti, kernel, orologio) e proporre cosa fare e quando, con il rischio di ogni passo. Non installare, riavviare o cambiare niente senza la mia conferma esplicita.\n\n${brief(info)}`,
    });
  };

  const updates = info?.updates ?? [];
  const sorted = [...updates].sort((a, b) => Number(b.security) - Number(a.security) || a.name.localeCompare(b.name));

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
        <ShieldCheck className="size-4 text-sky-600" />
        <span className="font-semibold">Sistema</span>
        {info && <span className="text-zinc-500">{info.os} · acceso da {uptime(info.uptimeSecs)}</span>}
        <div className="flex-1" />
        <button className="btn px-2 py-0.5 text-xs" onClick={askAgent} disabled={!info} title="Nuova indagine con lo stato del sistema: l'agente analizza e propone, tu confermi">
          <Bot className="size-3.5" /> Indaga con un agente
        </button>
        <button className="btn px-2 py-0.5" onClick={() => void load()} title="Leggi di nuovo">
          <RefreshCw className={`size-3.5 ${busy ? "animate-spin" : ""}`} />
        </button>
        <HelpButton topic="sistema-e-servizi#sistema" />
        <button className="btn px-1.5 py-0.5" onClick={onClose} title="Chiudi">
          <X className="size-3.5" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto p-3 text-xs">
        {error && <p className="mb-2 bg-red-50 px-2 py-1 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
        {!info && busy && (
          <p className="flex items-center gap-1.5 text-zinc-500">
            <Loader2 className="size-3.5 animate-spin" /> Lettura dello stato del sistema…
          </p>
        )}
        {info && (
          <>
            {info.advisories.length > 0 ? (
              <div className="mb-3 grid gap-2 lg:grid-cols-2">
                {info.advisories.map((a) => (
                  <Advice key={a.id} a={a} onType={typeCommand} onCopy={copy} />
                ))}
              </div>
            ) : (
              <p className="mb-3 text-emerald-700 dark:text-emerald-400">Niente da segnalare: aggiornato, senza riavvii in sospeso, orologio sincronizzato.</p>
            )}
            <div className="grid gap-2 lg:grid-cols-2">
              <Box title="Avvii">
                <p className="mb-1 text-zinc-500">
                  Acceso da {uptime(info.uptimeSecs)}
                  {info.bootTime && ` (dal ${info.bootTime})`}
                </p>
                {info.boots.length === 0 && <p className="text-zinc-500">Storico degli avvii non leggibile (né last né il journal).</p>}
                {info.boots.length > 0 && (
                  <table className="w-full text-left">
                    <thead className="text-zinc-500">
                      <tr>
                        <th className="py-0.5 pr-2 font-normal">Avvio</th>
                        <th className="py-0.5 pr-2 font-normal">Fine</th>
                        <th className="py-0.5 pr-2 font-normal">Come è finito</th>
                        {info.bootsSource === "last" && <th className="py-0.5 font-normal">Kernel</th>}
                      </tr>
                    </thead>
                    <tbody>
                      {info.boots.map((b, i) => (
                        <tr key={`${b.start}-${i}`} className="border-t border-zinc-100 dark:border-zinc-800">
                          <td className="py-0.5 pr-2 font-mono whitespace-nowrap">{b.start}</td>
                          <td className="py-0.5 pr-2 font-mono whitespace-nowrap">{b.end ?? "—"}</td>
                          <td className="py-0.5 pr-2">{b.end == null ? <span className="text-emerald-700 dark:text-emerald-400">in corso</span> : b.clean == null ? <span className="text-zinc-500">non si sa</span> : b.clean ? "spento regolarmente" : <span className="font-semibold text-red-600">di colpo</span>}</td>
                          {info.bootsSource === "last" && <td className="py-0.5 font-mono text-zinc-500">{b.kernel}</td>}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}
                {info.bootsSource === "journal" && <p className="mt-1 text-[11px] text-zinc-500">Dal journal: dice quando, non se lo spegnimento è stato regolare (manca last).</p>}
              </Box>

              <Box title="Riavvio e kernel">
                <p>Riavvio necessario: {info.rebootRequired ? <span className="font-semibold text-amber-600">sì</span> : <span className="text-emerald-700 dark:text-emerald-400">no</span>}</p>
                {info.rebootPkgs.length > 0 && <p className="text-zinc-500">Lo chiedono: {info.rebootPkgs.join(", ")}</p>}
                <p className="mt-1">
                  Kernel in uso <span className="font-mono">{info.kernel}</span>
                  {info.kernelNewest ? (
                    <>
                      {" "}
                      · installato <span className="font-mono text-amber-600">{info.kernelNewest}</span> (si attiva al riavvio)
                    </>
                  ) : (
                    <span className="text-zinc-500"> · il più recente installato</span>
                  )}
                </p>
              </Box>

              <Box title="Aggiornamenti">
                {info.updates == null ? (
                  <p className="text-zinc-500">Non è un sistema Debian/Ubuntu (manca apt): conteggio non disponibile.</p>
                ) : (
                  <>
                    <p className="mb-1">
                      {updates.length === 0 ? (
                        <span className="text-emerald-700 dark:text-emerald-400">Nessun aggiornamento in attesa</span>
                      ) : (
                        <>
                          {updates.length} in attesa, <span className={updates.some((u) => u.security) ? "font-semibold text-amber-600" : ""}>{updates.filter((u) => u.security).length} di sicurezza</span>
                        </>
                      )}
                      {info.aptAgeDays != null && <span className="text-zinc-500"> · elenco dei pacchetti di {info.aptAgeDays < 1 ? "oggi" : `${Math.round(info.aptAgeDays)} giorni fa`}</span>}
                    </p>
                    {sorted.length > 0 && (
                      <table className="w-full text-left">
                        <tbody>
                          {(allUpdates ? sorted : sorted.slice(0, 12)).map((u) => (
                            <tr key={u.name} className="border-t border-zinc-100 dark:border-zinc-800">
                              <td className="py-0.5 pr-2 font-mono">
                                {u.name}
                                {u.security && <span className="ml-1.5 rounded bg-amber-100 px-1 font-sans text-[10px] text-amber-800 dark:bg-amber-950 dark:text-amber-300">sicurezza</span>}
                              </td>
                              <td className="truncate py-0.5 font-mono text-zinc-500" title={`${u.from} → ${u.to}`}>
                                {u.from} → {u.to}
                              </td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    )}
                    {sorted.length > 12 && (
                      <button className="mt-1 text-sky-700 hover:underline dark:text-sky-400" onClick={() => setAllUpdates((v) => !v)}>
                        {allUpdates ? "Mostra meno" : `Mostra tutti (${sorted.length})`}
                      </button>
                    )}
                  </>
                )}
              </Box>

              <Box title="Aggiornamenti automatici e orologio">
                <p>
                  unattended-upgrades: {info.unattended == null ? <span className="text-zinc-500">non installato</span> : yesNo(info.unattended === "enabled" && info.unattendedPeriodic !== false, "attivo", info.unattended === "enabled" ? "installato ma spento in APT::Periodic" : info.unattended)}
                </p>
                {info.unattendedLog.length > 0 && <pre className="mt-1 max-h-24 overflow-auto rounded bg-zinc-100 p-1.5 font-mono text-[11px] whitespace-pre-wrap text-zinc-600 select-text dark:bg-zinc-800 dark:text-zinc-400">{info.unattendedLog.join("\n")}</pre>}
                <p className="mt-1">
                  Orologio: {yesNo(info.ntpSynced, "sincronizzato", "non sincronizzato")}
                  {info.ntp === false && <span className="text-amber-600"> · NTP spento</span>}
                  {info.timezone && <span className="text-zinc-500"> · fuso {info.timezone}</span>}
                </p>
              </Box>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
