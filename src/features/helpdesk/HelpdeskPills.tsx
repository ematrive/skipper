/**
 * «Richieste di assistenza»: the mails to helpdesk@ that Claude recognised as support requests.
 * A pill for each one waiting and arrived in the last day, wherever the user is: «La prendo io»
 * books it for the team (the first wins) and opens «Nuova indagine» already filled in. Older ones
 * wait in the Home card. See `helpdesk.rs`.
 */
import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink, Inbox, Loader2, Mail, Minimize2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { helpdeskApi, investigationApi, toAppError, type HelpRequest, type Investigation } from "../../lib/api";
import { formDialog } from "../../lib/dialog";
import { gmailSearch, inEvidence, mergeTargets, putHelpRequest, reloadHelpdesk, useHelpdesk, waiting } from "../../lib/helpdesk";
import { ago } from "../../lib/newsText";
import { notify } from "../../lib/notify";
import { useFloatSide } from "../../lib/webpages";
import { openInvestigation } from "../agents/InvestigationDialog";

const HIDDEN_KEY = "connector:helpdeskHidden";
/** Reduced by hand to one bubble, like the brave pills: remembered until opened again. */
const REDUCED_KEY = "connector:helpdeskReduced";
export const OPEN_EVENT = "connector:helpdesk-open";


function loadHidden(): string[] {
  try {
    return JSON.parse(localStorage.getItem(HIDDEN_KEY) ?? "[]");
  } catch {
    return [];
  }
}

/** «La prendo io» and the investigation filled in; who comes second is told who took it. */
export async function takeRequest(r: HelpRequest) {
  try {
    const t = await helpdeskApi.update(r.id, "take");
    putHelpRequest(t);
    // A customer who wrote again after the investigation: the same one, not a new one.
    openInvestigation(t.investigation ? { id: t.investigation } : { request: t });
  } catch (e) {
    notify(`Richiesta di assistenza: ${toAppError(e).message}`, "warn");
  }
}

export async function changeRequest(r: HelpRequest, action: "release" | "dismiss" | "restore", ok?: string) {
  try {
    putHelpRequest(await helpdeskApi.update(r.id, action));
    if (ok) notify(ok);
  } catch (e) {
    notify(`Richiesta di assistenza: ${toAppError(e).message}`, "err");
  }
}

/** Investigations of the last 7 days without a helpdesk request (taken «Da Gmail» or written by
 *  hand): a request can join them too. The ones with a request are reached through it. */
async function investigationTargets(r: HelpRequest, now = Date.now()): Promise<Investigation[]> {
  const all = await investigationApi.list(r.serverId ?? undefined).catch(() => [] as Investigation[]);
  return all.filter((i) => !i.request && now - Date.parse(i.updatedAt || i.created) < 7 * 86_400_000).sort((a, b) => (b.updatedAt || b.created).localeCompare(a.updatedAt || a.created));
}

/** «Unisci a…»: the customer wrote again (another subject, the forgotten attachment, a reply to
 *  an investigation): `r` becomes part of a request, or of an investigation, chosen here. */
export async function mergeRequest(r: HelpRequest, list: HelpRequest[]) {
  const targets = mergeTargets(list, r);
  const invs = await investigationTargets(r);
  if (!targets.length && !invs.length) return notify("Nessun'altra richiesta né indagine degli ultimi 7 giorni a cui unirla", "info");
  const when = (d: string) => new Date(d).toLocaleString("it-IT", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });
  const options = [
    // The requests first: the likeliest (same sender, same thread) is the one proposed.
    ...targets.map((x) => ({ value: x.id, label: `${x.serverName || x.fromDomain}: ${x.title} · ${x.from} · ${when(x.received)}` })),
    ...invs.map((i) => ({ value: `inv:${i.id}`, label: `Indagine ${i.status}: ${i.serverName}: ${i.title} · ${when(i.created)}` })),
  ];
  const v = await formDialog({
    title: `Unisci «${r.title}»`,
    body: "A una richiesta: le sue mail diventano parte di quella, che le conta e le passa all'indagine, e questa sparisce per tutti. A un'indagine senza richiesta (presa Da Gmail o scritta a mano): la richiesta si collega all'indagine, e se l'indagine è chiusa è risolta.",
    fields: [{ name: "into", label: "Unisci a", value: options[0]!.value, options }],
    confirmLabel: "Unisci",
  });
  if (!v?.into) return;
  try {
    if (v.into.startsWith("inv:")) {
      const t = await helpdeskApi.update(r.id, "attach", v.into.slice(4));
      reloadHelpdesk();
      return notify(t.status === "risolta" ? "Collegata all'indagine chiusa: risolta per tutti" : "Collegata all'indagine e presa da te");
    }
    const t = await helpdeskApi.merge(r.id, v.into);
    reloadHelpdesk();
    notify(`Unita a «${t.title}»`);
  } catch (e) {
    notify(`Richiesta di assistenza: ${toAppError(e).message}`, "err");
  }
}

/** Above the brave pills (bottom corner, one or more rows), wherever they are. */
function useAboveBrave() {
  const [bottom, setBottom] = useState(40);
  useEffect(() => {
    const measure = () => {
      const el = document.querySelector("[data-brave-pills]");
      const r = el?.getBoundingClientRect();
      setBottom(r && r.height > 0 && r.bottom > window.innerHeight - 120 ? Math.round(window.innerHeight - r.top + 8) : 40);
    };
    measure();
    const t = window.setInterval(measure, 1000);
    return () => window.clearInterval(t);
  }, []);
  return bottom;
}

function useMinute() {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(t);
  }, []);
  return now;
}

export function HelpdeskPills() {
  const list = useHelpdesk();
  const now = useMinute();
  const [hidden, setHidden] = useState(loadHidden);
  const [expanded, setExpanded] = useState(false);
  const [reduced, setReduced] = useState(() => localStorage.getItem(REDUCED_KEY) === "1");
  const reduce = (r: boolean) => {
    setReduced(r);
    try {
      localStorage.setItem(REDUCED_KEY, r ? "1" : "0");
    } catch {
      /* only a convenience */
    }
  };
  // Asked from the sidebar: every request waiting, also the older ones.
  const [all, setAll] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  // Like the brave pills: beside a web page in the corner, not over it (it would hide it).
  const place = useFloatSide(560, 160, 320);
  const bottom = useAboveBrave();
  useEffect(() => {
    const on = () => {
      setAll(true);
      setExpanded(true);
    };
    window.addEventListener(OPEN_EVENT, on);
    return () => window.removeEventListener(OPEN_EVENT, on);
  }, []);
  const pills = (all ? waiting(list) : inEvidence(list, now).filter((r) => !hidden.includes(r.id)))
    .sort((a, b) => Number(b.urgent) - Number(a.urgent) || b.received.localeCompare(a.received));
  const none = !pills.length;
  useEffect(() => {
    if (none) setAll(false);
  }, [none]);
  if (none) return null;
  const hide = (id: string) => {
    const h = [...hidden, id].slice(-200);
    setHidden(h);
    try {
      localStorage.setItem(HIDDEN_KEY, JSON.stringify(h));
    } catch {
      /* only a convenience */
    }
  };
  const act = async (r: HelpRequest, f: () => Promise<void>) => {
    setBusy(r.id);
    try {
      await f();
    } finally {
      setBusy(null);
    }
  };
  const collapsed = !all && (reduced || (pills.length > 2 && !expanded));
  return (
    <div
      data-overlay-ignore={place.side === "over" ? undefined : ""}
      className={`fixed z-40 flex max-w-[min(720px,90vw)] flex-col gap-1 ${place.side === "left" ? "items-start" : "items-end"}`}
      style={place.side === "left" ? { left: 16, bottom, maxWidth: place.width } : { right: 16, bottom }}
      data-helpdesk-pills
    >
      {collapsed ? (
        <button
          role="status"
          className={`anim-pop flex items-center gap-1.5 rounded-full py-1 pr-3 pl-2 text-xs font-semibold text-white shadow-lg ${pills.some((r) => r.urgent) ? "bg-red-600" : "bg-violet-600"}`}
          onClick={() => {
            setExpanded(true);
            reduce(false);
          }}
          title={pills.map((r) => `${r.serverName || r.fromDomain}: ${r.title}`).join("\n")}
        >
          <Inbox className="size-3.5" /> {pills.length === 1 ? "1 richiesta di assistenza" : `${pills.length} richieste di assistenza`}
        </button>
      ) : (
        pills.map((r, i) => (
          <div
            key={r.id}
            role="status"
            className={`anim-pop flex max-w-full items-center gap-2 rounded-full py-0.5 pr-1.5 pl-2.5 text-xs text-white shadow-lg ${r.urgent ? "bg-red-600" : "bg-violet-600"}`}
            title={`${r.from} (${r.fromDomain}) · ${r.subject}${r.summary ? `\n${r.summary}` : ""}${r.serverName ? `\nServer: ${r.serverName} (sicurezza ${r.confidence})` : "\nServer non riconosciuto"}${r.alternatives.length ? ` · oppure ${r.alternatives.join(", ")}` : ""}`}
          >
            <Mail className="size-3.5 shrink-0" />
            <span className="min-w-0 truncate">
              <b>{r.serverName || r.fromDomain || "Cliente?"}</b>
              {r.serverName && r.confidence === "bassa" ? "?" : ""}: {r.title} · <span className="opacity-80">{ago(r.received, new Date(now))}</span>
              {r.messages > 1 && <span className="opacity-80"> · {r.messages} mail</span>}
            </span>
            <button className="shrink-0 rounded-full bg-white/25 px-2 py-0.5 font-semibold hover:bg-white/40" disabled={busy === r.id} onClick={() => void act(r, () => takeRequest(r))} title="La prenoti per il team e si apre «Nuova indagine» con la mail">
              {busy === r.id ? <Loader2 className="size-3 animate-spin" /> : "La prendo io"}
            </button>
            <button className="shrink-0 rounded-full bg-white/10 px-2 py-0.5 hover:bg-white/30" disabled={busy === r.id} onClick={() => void act(r, () => changeRequest(r, "dismiss", "Segnata come «non è assistenza» per tutti"))} title="Non è una richiesta di assistenza: sparisce per tutti (si ripristina dalla Home)">
              Non è assistenza
            </button>
            {r.investigation ? (
              <button className="shrink-0 rounded-full bg-white/10 px-2 py-0.5 hover:bg-white/30" onClick={() => openInvestigation({ id: r.investigation! })} title="Il cliente ha riscritto dopo l'indagine: aprila">
                Indagine
              </button>
            ) : (
              <button className="shrink-0 rounded-full bg-white/10 px-2 py-0.5 hover:bg-white/30" disabled={busy === r.id} onClick={() => void act(r, () => mergeRequest(r, list))} title="Il cliente ha riscritto (per esempio con l'allegato dimenticato): questa mail va in un'altra richiesta">
                Unisci a…
              </button>
            )}
            <button className="shrink-0 rounded-full p-0.5 hover:bg-white/20" onClick={() => void openUrl(gmailSearch(r))} title="Apri in Gmail">
              <ExternalLink className="size-3.5" />
            </button>
            <button className="shrink-0 rounded-full p-0.5 hover:bg-white/20" onClick={() => hide(r.id)} title="Nascondi la pillola su questo Mac: la richiesta resta in attesa nella Home">
              <X className="size-3.5" />
            </button>
            {i === 0 && (
              <button
                className="shrink-0 rounded-full p-0.5 hover:bg-white/20"
                onClick={() => {
                  setExpanded(false);
                  setAll(false);
                  reduce(true);
                }}
                title="Riduci a una bolla con il numero delle richieste: un clic la riapre"
              >
                <Minimize2 className="size-3.5" />
              </button>
            )}
          </div>
        ))
      )}
    </div>
  );
}
