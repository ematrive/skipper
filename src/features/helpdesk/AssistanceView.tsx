/**
 * «Assistenza»: every investigation (all servers) and the helpdesk requests without one, in one
 * list with filters (kind, status, server or customer, period, text, mine). Older than a month the
 * requests come from the history of the team's archive (`helpdesk_history`). A click opens the
 * investigation, or the request with the actions of the Home.
 */
import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronDown, ChevronRight, ExternalLink, LifeBuoy, Loader2, Mail, Search } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api, helpdeskApi, investigationApi, type HelpRequest, type Investigation, type ServerConfig } from "../../lib/api";
import { DEFAULT_FILTERS, FILTERS_EVENT, takeAssistanceFilters, type AssistanceFilters, type AssistancePeriod, type AssistanceStatus } from "../../lib/assistance";
import { gmailSearch, useHelpdesk } from "../../lib/helpdesk";
import { INVESTIGATIONS_CHANGED } from "../../lib/teamInvestigations";
import { openInvestigation } from "../agents/InvestigationDialog";
import { changeRequest, mergeRequest, takeRequest } from "./HelpdeskPills";

const KEY = "connector:assistanceFilters";
const DAY = 86_400_000;
const REQ_STATUS: Record<HelpRequest["status"], string> = { attesa: "in attesa", presa: "presa", scartata: "non è assistenza", risolta: "risolta", unita: "unita" };
const PERIODS: { v: AssistancePeriod; label: string }[] = [
  { v: 7, label: "7 giorni" },
  { v: 30, label: "30 giorni" },
  { v: 90, label: "3 mesi" },
  { v: 365, label: "1 anno" },
  { v: 0, label: "Tutto" },
];

type Row = { kind: "inv"; at: string; inv: Investigation } | { kind: "req"; at: string; req: HelpRequest; old: boolean };

function loadFilters(): AssistanceFilters {
  try {
    return { ...DEFAULT_FILTERS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return DEFAULT_FILTERS;
  }
}

const when = (iso: string) => new Date(iso).toLocaleString("it", { dateStyle: "short", timeStyle: "short" });
const firstLine = (s: string) => s.split("\n").map((l) => l.trim()).find(Boolean) ?? "";

export function AssistanceView() {
  const [f, setF] = useState<AssistanceFilters>(() => {
    // Opened from the Home or a Panoramica: those filters on the defaults, not on the remembered ones.
    const asked = takeAssistanceFilters();
    return asked ? { ...DEFAULT_FILTERS, ...asked } : loadFilters();
  });
  const [invs, setInvs] = useState<Investigation[] | null>(null);
  const [servers, setServers] = useState<ServerConfig[]>([]);
  const [me, setMe] = useState("");
  const live = useHelpdesk();
  const [old, setOld] = useState<HelpRequest[] | null>(null);
  const [loadingOld, setLoadingOld] = useState(false);
  const [oldFailed, setOldFailed] = useState(false);
  const [open, setOpen] = useState<string | null>(null);

  useEffect(() => {
    try {
      localStorage.setItem(KEY, JSON.stringify(f));
    } catch {
      /* not remembered */
    }
  }, [f]);
  // Opened again from the Home or a Panoramica with other filters.
  useEffect(() => {
    const on = (e: Event) => {
      takeAssistanceFilters();
      setF({ ...DEFAULT_FILTERS, ...(e as CustomEvent<Partial<AssistanceFilters>>).detail });
    };
    window.addEventListener(FILTERS_EVENT, on);
    return () => window.removeEventListener(FILTERS_EVENT, on);
  }, []);
  useEffect(() => {
    const load = () => void investigationApi.list().then(setInvs, () => setInvs([]));
    load();
    void api.listServers().then(setServers, () => {});
    void api.teamStatus().then((t) => setMe(t?.settings?.displayName || t?.defaultDisplayName || ""), () => {});
    window.addEventListener(INVESTIGATIONS_CHANGED, load);
    window.addEventListener("connector:agent-started", load);
    return () => {
      window.removeEventListener(INVESTIGATIONS_CHANGED, load);
      window.removeEventListener("connector:agent-started", load);
    };
  }, []);
  // Older than a month: the history, read once when the period reaches it.
  const needOld = f.period === 0 || f.period > 30;
  useEffect(() => {
    if (!needOld || old) return;
    setLoadingOld(true);
    void helpdeskApi
      .history(true)
      .then(setOld, () => {
        setOld([]);
        setOldFailed(true);
      })
      .finally(() => setLoadingOld(false));
  }, [needOld, old]);

  const group = useMemo(() => new Map(servers.map((s) => [s.id, s.group.trim()])), [servers]);
  const customers = useMemo(() => [...new Set(servers.map((s) => s.group.trim()).filter(Boolean))].sort((a, b) => a.localeCompare(b)), [servers]);

  const rows = useMemo(() => {
    const liveIds = new Set(live.map((r) => r.id));
    const reqs: Row[] = [...live.map((r) => ({ r, old: false })), ...(needOld ? (old ?? []).filter((r) => !liveIds.has(r.id)).map((r) => ({ r, old: true })) : [])]
      // With an investigation the request is that investigation's row, unless it is waiting again
      // (a new mail after it was solved): «N in attesa» counts it.
      .filter(({ r }) => r.status !== "unita" && (!r.investigation || r.status === "attesa"))
      .map(({ r, old }) => ({ kind: "req", at: r.lastAt || r.received, req: r, old }));
    const all: Row[] = [...(invs ?? []).map((i): Row => ({ kind: "inv", at: i.updatedAt || i.created, inv: i })), ...reqs];
    const since = f.period ? Date.now() - f.period * DAY : 0;
    const words = f.q.toLowerCase().split(/\s+/).filter(Boolean);
    return all
      .filter((x) => f.kind === "all" || x.kind === f.kind)
      .filter((x) => !since || Date.parse(x.at) >= since)
      .filter((x) => {
        const sid = x.kind === "inv" ? x.inv.serverId : x.req.serverId;
        if (f.server && sid !== f.server) return false;
        if (f.customer && (!sid || group.get(sid) !== f.customer)) return false;
        return true;
      })
      .filter((x) => {
        // Mails that are not support only with their own filter.
        const aside = x.kind === "req" && (!x.req.support || x.req.status === "scartata");
        if (!f.status) return !aside;
        if (f.status === "scartata") return aside;
        if (x.kind === "inv") return x.inv.status === f.status;
        return !aside && x.req.status === f.status;
      })
      .filter((x) => {
        if (!f.mine) return true;
        return x.kind === "inv" ? !x.inv.remote : !!me && x.req.takenBy === me;
      })
      .filter((x) => {
        if (!words.length) return true;
        const hay = (x.kind === "inv" ? `${x.inv.title} ${x.inv.sentText} ${x.inv.outcome} ${x.inv.reply} ${x.inv.serverName}` : `${x.req.title} ${x.req.summary} ${x.req.text} ${x.req.subject} ${x.req.from} ${x.req.fromDomain} ${x.req.serverName}`).toLowerCase();
        return words.every((w) => hay.includes(w));
      })
      .sort((a, b) => b.at.localeCompare(a.at));
  }, [invs, live, old, needOld, f, group, me]);

  const waiting = live.filter((r) => r.support && r.status === "attesa").length;
  const set = (p: Partial<AssistanceFilters>) => setF((c) => ({ ...c, ...p }));
  const changed = JSON.stringify(f) !== JSON.stringify(DEFAULT_FILTERS);

  return (
    <div className="flex h-full min-h-0 flex-col" data-assistance>
      <header className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <LifeBuoy className="size-5 text-violet-600" />
        <h1 className="font-semibold">Assistenza</h1>
        <span className="text-xs text-zinc-500">indagini di tutti i server e richieste di assistenza senza indagine</span>
        {waiting > 0 && (
          <button className="rounded-full bg-violet-600 px-2 text-xs font-semibold text-white" onClick={() => setF({ ...DEFAULT_FILTERS, kind: "req", status: "attesa", period: 0 })} title="Mostra solo le richieste in attesa">
            {waiting} in attesa
          </button>
        )}
        <div className="flex-1" />
        <button className="btn" onClick={() => openInvestigation({ serverId: f.server || undefined })}>
          <Search className="size-4" /> Nuova indagine
        </button>
      </header>
      <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-4 py-2 text-xs dark:border-zinc-800">
        <input className="field w-56 py-1 text-xs" placeholder="Cerca in titolo, segnalazione, esito, mittente…" value={f.q} onChange={(e) => set({ q: e.target.value })} aria-label="Cerca" />
        <select className="field w-auto py-1 text-xs" value={f.kind} onChange={(e) => set({ kind: e.target.value as AssistanceFilters["kind"] })} aria-label="Tipo">
          <option value="all">Indagini e richieste</option>
          <option value="inv">Solo indagini</option>
          <option value="req">Solo richieste senza indagine</option>
        </select>
        <select className="field w-auto py-1 text-xs" value={f.status} onChange={(e) => set({ status: e.target.value as AssistanceStatus })} aria-label="Stato">
          <option value="">Ogni stato</option>
          <optgroup label="Indagini">
            <option value="aperta">aperte</option>
            <option value="chiusa">chiuse</option>
          </optgroup>
          <optgroup label="Richieste">
            <option value="attesa">in attesa</option>
            <option value="presa">prese</option>
            <option value="risolta">risolte</option>
            <option value="scartata">non assistenza</option>
          </optgroup>
        </select>
        <select className="field w-auto max-w-48 py-1 text-xs" value={f.customer} onChange={(e) => set({ customer: e.target.value, server: "" })} aria-label="Cliente">
          <option value="">Tutti i clienti</option>
          {customers.map((c) => (
            <option key={c} value={c}>
              {c}
            </option>
          ))}
        </select>
        <select className="field w-auto max-w-56 py-1 text-xs" value={f.server} onChange={(e) => set({ server: e.target.value })} aria-label="Server">
          <option value="">Tutti i server</option>
          {servers
            .filter((s) => !f.customer || s.group.trim() === f.customer)
            .map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
        </select>
        <select className="field w-auto py-1 text-xs" value={f.period} onChange={(e) => set({ period: Number(e.target.value) as AssistancePeriod })} aria-label="Periodo">
          {PERIODS.map((p) => (
            <option key={p.v} value={p.v}>
              {p.label}
            </option>
          ))}
        </select>
        <label className="flex items-center gap-1 text-zinc-600 dark:text-zinc-400" title="Le indagini aperte da te e le richieste prese da te">
          <input type="checkbox" checked={f.mine} onChange={(e) => set({ mine: e.target.checked })} /> Solo le mie
        </label>
        {changed && (
          <button className="text-sky-600 hover:underline" onClick={() => setF(DEFAULT_FILTERS)}>
            Togli i filtri
          </button>
        )}
        <span className="ml-auto text-zinc-500 tabular-nums">
          {loadingOld && <Loader2 className="mr-1 inline size-3 animate-spin" />}
          {oldFailed && <span className="mr-2 text-amber-600">storico non letto, si vedono solo gli ultimi 30 giorni ·</span>}
          {rows.length} {rows.length === 1 ? "elemento" : "elementi"}
        </span>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {!invs ? (
          <p className="p-4 text-sm text-zinc-500">Caricamento…</p>
        ) : rows.length === 0 ? (
          <p className="p-4 text-sm text-zinc-500">Niente con questi filtri.{needOld ? "" : " Le richieste più vecchie di 30 giorni si vedono con un periodo più lungo."}</p>
        ) : (
          <ul className="divide-y divide-zinc-100 dark:divide-zinc-800">
            {rows.map((x) =>
              x.kind === "inv" ? (
                <li key={`i:${x.inv.id}`}>
                  <button className="flex w-full items-center gap-3 px-4 py-2 text-left hover:bg-zinc-50 dark:hover:bg-zinc-800/40" onClick={() => openInvestigation({ id: x.inv.id })}>
                    <span className={`size-2 shrink-0 rounded-full ${x.inv.status === "chiusa" ? "bg-zinc-400" : "bg-violet-500"}`} title={`indagine ${x.inv.status}`} />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-sm">
                        <b>{x.inv.serverName}</b>: {x.inv.title}
                        {x.inv.request && <span className="ml-2 rounded bg-violet-100 px-1 text-[10px] text-violet-700 dark:bg-violet-950 dark:text-violet-300">da helpdesk</span>}
                      </span>
                      <span className="block truncate text-xs text-zinc-500">
                        indagine {x.inv.status} · {when(x.inv.created)}
                        {x.inv.by ? ` · ${x.inv.remote ? `di ${x.inv.by}` : x.inv.by}` : ""}
                        {x.inv.outcome ? ` · ${firstLine(x.inv.outcome)}` : ""}
                      </span>
                    </span>
                  </button>
                </li>
              ) : (
                <RequestRow key={`r:${x.req.id}`} r={x.req} old={x.old} list={live} open={open === x.req.id} onToggle={() => setOpen(open === x.req.id ? null : x.req.id)} />
              ),
            )}
          </ul>
        )}
      </div>
    </div>
  );
}

/** A helpdesk request without an investigation: one line, opened with its text and actions. */
function RequestRow({ r, old, list, open, onToggle }: { r: HelpRequest; old: boolean; list: HelpRequest[]; open: boolean; onToggle: () => void }) {
  const dot = r.status === "attesa" ? (r.urgent ? "bg-red-600" : "bg-amber-500") : r.status === "presa" ? "bg-sky-500" : "bg-zinc-300 dark:bg-zinc-600";
  return (
    <li>
      <button className="flex w-full items-center gap-3 px-4 py-2 text-left hover:bg-zinc-50 dark:hover:bg-zinc-800/40" onClick={onToggle}>
        <span className={`size-2 shrink-0 rounded-full ${dot}`} title={`richiesta ${REQ_STATUS[r.status]}`} />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm">
            {r.urgent && r.status === "attesa" && <span className="mr-1 font-semibold text-red-600">urgente</span>}
            <b>{r.serverName || r.fromDomain || "Cliente?"}</b>: {r.title}
            <Mail className="ml-2 inline size-3 text-zinc-400" />
          </span>
          <span className="block truncate text-xs text-zinc-500">
            richiesta {REQ_STATUS[r.status]}
            {r.takenBy && (r.status === "presa" || r.status === "risolta") ? ` da ${r.takenBy}` : ""} · {when(r.received)} · {r.from}
            {r.messages > 1 ? ` · ${r.messages} mail` : ""}
            {r.closingReply ? ` · il cliente ha risposto: «${r.closingReply}»` : r.summary ? ` · ${r.summary}` : ""}
          </span>
        </span>
        {open ? <ChevronDown className="size-4 text-zinc-400" /> : <ChevronRight className="size-4 text-zinc-400" />}
      </button>
      {open && (
        <div className="px-9 pb-3 text-xs">
          <p className="mb-2 whitespace-pre-wrap text-zinc-600 select-text dark:text-zinc-400">{r.text || r.summary}</p>
          <div className="flex flex-wrap items-center gap-3">
            {old ? (
              <span className="text-zinc-500">Nello storico (più vecchia di 30 giorni): si legge, non si cambia.</span>
            ) : (
              <>
                {r.investigation ? (
                  <button className="text-sky-600 hover:underline" onClick={() => openInvestigation({ id: r.investigation! })}>
                    Indagine
                  </button>
                ) : (
                  r.status === "attesa" && (
                    <button className="text-sky-600 hover:underline" onClick={() => void takeRequest(r)}>
                      La prendo io
                    </button>
                  )
                )}
                {r.status === "presa" && (
                  <>
                    <button className="text-sky-600 hover:underline" onClick={() => openInvestigation({ request: r })}>
                      Avvia l'indagine
                    </button>
                    <button className="text-sky-600 hover:underline" onClick={() => void changeRequest(r, "release")}>
                      Lascia
                    </button>
                  </>
                )}
                {(r.status === "attesa" || r.status === "presa") && r.support && (
                  <button className="text-sky-600 hover:underline" onClick={() => void changeRequest(r, "dismiss", "Segnata come «non è assistenza» per tutti")}>
                    Non è assistenza
                  </button>
                )}
                {(r.status === "scartata" || !r.support) && (
                  <button className="text-sky-600 hover:underline" onClick={() => void changeRequest(r, "restore", "Rimessa in attesa per tutti")}>
                    È assistenza
                  </button>
                )}
                {r.status === "risolta" && (
                  <button className="text-sky-600 hover:underline" onClick={() => void changeRequest(r, "restore", "Rimessa in attesa per tutti")}>
                    Rimetti in attesa
                  </button>
                )}
                {!r.investigation && (
                  <button className="text-sky-600 hover:underline" onClick={() => void mergeRequest(r, list)}>
                    Unisci a…
                  </button>
                )}
              </>
            )}
            <button className="flex items-center gap-1 text-sky-600 hover:underline" onClick={() => void openUrl(gmailSearch(r))}>
              <ExternalLink className="size-3" /> Apri in Gmail
            </button>
          </div>
        </div>
      )}
    </li>
  );
}
