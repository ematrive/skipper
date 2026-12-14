/**
 * «Nuova indagine»: the customer's e-mail and screenshots → a brief for an agent on the server.
 * Personal data are masked (with a preview the user can correct); the agent starts in the
 * server's terminal and reads the brief by itself. Investigations stay in Skipper (history) and,
 * on a server shared with the team, go to the team archive without the original text.
 */
import { Bot, Check, ChevronDown, ChevronRight, Copy, ExternalLink, FileText, ImagePlus, Mail, Loader2, RefreshCw, Search, ShieldCheck, Trash2, X } from "lucide-react";
import { elementAtDrop } from "../../lib/nativeDrop";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AGENT_NAMES, agentApi, api, googleApi, helpdeskApi, investigationApi, toAppError, type ConnectionConfig, type GmailThread, type HelpRequest, type Investigation, type ReplyTone, type ServerConfig } from "../../lib/api";
import { ALL_APPS, laravelApps } from "../laravel/apps";
import { gmailSearch, PUBLIC_DOMAINS, putHelpRequest, requestOfThread, useHelpdesk } from "../../lib/helpdesk";
import { notify } from "../../lib/notify";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { openHelp } from "../../lib/help";
import { agentTabTitle, navigate } from "../../lib/nav";
import { braveOn, useBrave } from "../../lib/brave";
import { LOCAL_ID } from "../local/LocalWorkspace";
import { openBraveReport } from "../terminal/BravePanel";
import { GmailPicker } from "./GmailPicker";
import { ServerSelect } from "../sinlog/ServerSelect";
import { INVESTIGATIONS_CHANGED } from "../../lib/teamInvestigations";
import { openUrl } from "@tauri-apps/plugin-opener";
import { openAssistance } from "../../lib/assistance";

const NAMES = AGENT_NAMES;
/** The agent «Claude Code di Questo Mac»: runs on the Mac, reaches the server through Skipper. */
const MAC = "mac";
/** Where the agent runs, chosen by hand: "mac" or "server". Unset: Claude Code del Mac. */
const WHERE_KEY = "connector.investigation.where";
const agentName = (a: string) => (a === MAC ? "Claude Code del Mac" : (NAMES[a] ?? a));
const GUIDE_KEY = "connector:investigationGuide";
/** Domain of a customer's address → server: the old copy on this Mac, now in the servers' «Domini email». */
const DOMAINS_KEY = "connector:gmailDomains";
function loadDomains(): Record<string, string> {
  try {
    return JSON.parse(localStorage.getItem(DOMAINS_KEY) ?? "{}");
  } catch {
    return {};
  }
}
const gmailLink = (thread: string) => `https://mail.google.com/mail/u/0/#all/${thread}`;
/** How formal the reply is, by customer (the server's group, or the server without one). */
const TONE_KEY = "connector:replyTone";
const TONES: { id: ReplyTone; label: string; title: string }[] = [
  { id: "lei", label: "Lei", title: "Forma di cortesia: «Gentile …, Le scriviamo…»" },
  { id: "tu", label: "Tu", title: "«Ciao …, ti scriviamo…»" },
  { id: "voi", label: "Voi", title: "A un ufficio o a più persone: «Buongiorno a tutti, vi scriviamo…»" },
];
const customerKey = (s: ServerConfig) => s.group.trim() || s.id;
function rememberedTone(s: ServerConfig | undefined): ReplyTone | null {
  if (!s) return null;
  try {
    const t = JSON.parse(localStorage.getItem(TONE_KEY) ?? "{}")[customerKey(s)];
    return t === "lei" || t === "tu" || t === "voi" ? t : null;
  } catch {
    return null;
  }
}
function rememberTone(s: ServerConfig, t: ReplyTone) {
  try {
    const all = JSON.parse(localStorage.getItem(TONE_KEY) ?? "{}");
    all[customerKey(s)] = t;
    localStorage.setItem(TONE_KEY, JSON.stringify(all));
  } catch {
    /* not remembered */
  }
}
const EVENT = "connector:investigation";

/** Opens the dialog: a new investigation (optionally on a server), or an existing one. */
/** `title` / `text` prefill a new investigation (e.g. from an alarm of the monitor); `request`
 *  starts it from a helpdesk request (already taken): server, title and the mail from Gmail. */
export function openInvestigation(opts: { serverId?: string; id?: string; title?: string; text?: string; request?: HelpRequest } = {}) {
  window.dispatchEvent(new CustomEvent(EVENT, { detail: opts }));
}

/** The customer's domain into the server's «Domini email» (shared with the team); a conflict or
 *  an unreachable archive only means it is learnt next time. */
async function learnDomain(srv: ServerConfig, domain: string): Promise<boolean> {
  const d = domain.trim().toLowerCase();
  if (!d || PUBLIC_DOMAINS.includes(d) || (srv.mailDomains ?? []).includes(d)) return true;
  return api.saveServer({ ...srv, mailDomains: [...(srv.mailDomains ?? []), d] }, undefined, undefined, srv.share ? (srv.share.remoteRev ?? "") : "").then(
    () => true,
    () => false,
  );
}

/** Once: the domains remembered on this Mac go to the servers. */
let migrated = false;
async function migrateDomains(servers: ServerConfig[]) {
  if (migrated) return;
  migrated = true;
  const old = loadDomains();
  if (!Object.keys(old).length) return;
  const left: Record<string, string> = {};
  for (const [d, id] of Object.entries(old)) {
    const srv = servers.find((s) => s.id === id);
    if (srv && !servers.some((s) => s.mailDomains?.includes(d)) && !(await learnDomain(srv, d))) left[d] = id;
  }
  try {
    if (Object.keys(left).length) localStorage.setItem(DOMAINS_KEY, JSON.stringify(left));
    else localStorage.removeItem(DOMAINS_KEY);
  } catch {
    /* tried again next time */
  }
}

export function InvestigationHost() {
  const [open, setOpen] = useState<{ serverId?: string; id?: string; title?: string; text?: string; request?: HelpRequest; n: number } | null>(null);
  useEffect(() => {
    const on = (e: Event) => setOpen({ ...((e as CustomEvent).detail ?? {}), n: Date.now() });
    window.addEventListener(EVENT, on);
    return () => window.removeEventListener(EVENT, on);
  }, []);
  if (!open) return null;
  return <InvestigationDialog key={open.n} serverId={open.serverId ?? open.request?.serverId ?? undefined} id={open.id} initialTitle={open.title ?? open.request?.title} initialText={open.text ?? open.request?.text} request={open.request} onClose={() => setOpen(null)} />;
}

interface Shot {
  name: string;
  mime: string;
  dataUrl: string;
  /** Left out (signature, logo… or by hand): why. Shown greyed, not sent to the agent. */
  discarded?: string;
}
const MAX_SHOTS = 12;
/** Pasted or added screenshots after the kept ones, within the limit (the left out ones don't count). */
const addShots = (s: Shot[], more: Shot[]) => [...s, ...more.slice(0, Math.max(0, MAX_SHOTS - s.filter((x) => !x.discarded).length))];

/** What the cleaning of a mail from Gmail did, and the mail as it came (to put it back). */
interface CleanInfo {
  busy: boolean;
  signatures: number;
  discarded: number;
  /** Legal notices, «Inviato da iPhone»… taken out by the fixed rules. */
  notices: boolean;
  failed?: string;
  original: { text: string; shots: Shot[] };
}

const readFile = (f: File) =>
  new Promise<Shot>((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve({ name: f.name || "screenshot.png", mime: f.type || "image/png", dataUrl: String(r.result) });
    r.onerror = () => reject(r.error);
    r.readAsDataURL(f);
  });

function InvestigationDialog({ serverId, id, initialTitle, initialText, request, onClose }: { serverId?: string; id?: string; initialTitle?: string; initialText?: string; request?: HelpRequest; onClose: () => void }) {
  const [servers, setServers] = useState<ServerConfig[]>([]);
  const [server, setServer] = useState(serverId ?? "");
  const [existing, setExisting] = useState<Investigation | null>(null);
  const [title, setTitle] = useState(initialTitle ?? "");
  const [text, setText] = useState(initialText ?? "");
  const [mask, setMask] = useState(true);
  const [sent, setSent] = useState("");
  const [sentEdited, setSentEdited] = useState(false);
  const [defaultGuide, setDefaultGuide] = useState("");
  const [guide, setGuide] = useState("");
  const [showGuide, setShowGuide] = useState(false);
  const [shots, setShots] = useState<Shot[]>([]);
  const [shotsDirty, setShotsDirty] = useState(false);
  const [zoom, setZoom] = useState<Shot | null>(null);
  const [agents, setAgents] = useState<{ agent: string; version: string | null }[] | null>(null);
  const [agent, setAgent] = useState("");
  // Claude Code on this Mac: its version, null when not found, undefined while looking.
  const [macClaude, setMacClaude] = useState<string | null | undefined>(undefined);
  const [status, setStatus] = useState<"aperta" | "chiusa">("aperta");
  const [outcome, setOutcome] = useState("");
  /** Draft reply to the customer, its tone, and the tone the draft in the field was written in. */
  const [reply, setReply] = useState("");
  const [tone, setTone] = useState<ReplyTone>("lei");
  const [toneTouched, setToneTouched] = useState(false);
  const [replyTone, setReplyTone] = useState<ReplyTone>("lei");
  const [replyEdited, setReplyEdited] = useState(false);
  const [copied, setCopied] = useState(false);
  /** The waiting helpdesk request of a mail taken «Da Gmail»: linked at the saving, solved at the closing. */
  const [threadRequest, setThreadRequest] = useState<HelpRequest | null>(null);
  const helpdesk = useHelpdesk();
  const helpdeskRef = useRef(helpdesk);
  helpdeskRef.current = helpdesk;
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const [dropping, setDropping] = useState(false);
  /** Gmail thread of the report, and the customer's domain (to propose the server next time). */
  const [gmail, setGmail] = useState<string | null>(null);
  const [mailDomain, setMailDomain] = useState<string | null>(request?.fromDomain || null);
  const [picking, setPicking] = useState(false);
  /** The mail of the request is being looked for in this Mac's Gmail. */
  const [findingMail, setFindingMail] = useState(!!request);
  const [clean, setClean] = useState<CleanInfo | null>(null);
  /** The Laravel app it is about, when the server has more than one ("" = the default one); guessed from the text until chosen. */
  const [conns, setConns] = useState<ConnectionConfig[]>([]);
  const [app, setApp] = useState("");
  const [appTouched, setAppTouched] = useState(false);

  useEffect(() => {
    void api.listConnections().then(setConns, () => {});
    void api.listServers().then((l) => {
      setServers(l.filter((s) => s.ssh));
      // Classified by a colleague on a server this Mac does not have: chosen here.
      if (request?.serverId && !l.some((s) => s.id === request.serverId && s.ssh)) setServer("");
      void migrateDomains(l);
    }, () => {});
    // From a request: the whole thread from this Mac's Gmail (unmasked text, screenshots).
    if (request && !id)
      void (async () => {
        try {
          // Its conversation and the others of the request (a customer who wrote again with another subject).
          const first = await googleApi.threads(`rfc822msgid:${request.messageId}`);
          const ids = (request.followups ?? []).filter((m) => m && m !== request.messageId).slice(0, 20);
          const others = ids.length ? await googleApi.threads(`{${ids.map((m) => `rfc822msgid:${m}`).join(" ")}}`).catch(() => []) : [];
          const main = first[0]?.id ?? others[0]?.id;
          if (!main) return;
          const more = [...new Set(others.map((t) => t.id))].filter((t) => t !== main);
          applyThread(await googleApi.thread(main, more.length ? more : undefined));
        } catch {
          /* the masked text of the request stays */
        } finally {
          setFindingMail(false);
        }
      })();
    void investigationApi.defaultGuide().then((g) => {
      setDefaultGuide(g);
      if (!id) {
        let saved: string | null = null;
        try {
          saved = localStorage.getItem(GUIDE_KEY);
        } catch {
          /* none */
        }
        setGuide(saved ?? g);
      }
    });
    if (id)
      void (async () => {
        const inv = await investigationApi.get(id);
        setExisting(inv);
        setServer(inv.serverId);
        setApp(inv.app ?? "");
        setAppTouched(true);
        setTitle(inv.title);
        setText(inv.text);
        setMask(inv.mask);
        setSent(inv.sentText);
        setSentEdited(true);
        setGuide(inv.guide);
        setStatus(inv.status);
        setOutcome(inv.outcome);
        setReply(inv.reply ?? "");
        if (inv.tone) {
          setTone(inv.tone);
          setToneTouched(true);
        }
        setReplyTone(inv.tone || "lei");
        setGmail(inv.gmailThread ?? null);
        setShots(await investigationApi.images(id).catch(() => []));
      })().catch((e) => setError(toAppError(e).message));
  }, [id]);

  // An agent closed it or wrote a note while the dialog is open: history, and status and
  // outcome unless changed here.
  const current = useRef({ existing, status, outcome, reply });
  current.current = { existing, status, outcome, reply };
  useEffect(() => {
    if (!existing?.id) return;
    const id = existing.id;
    const reload = () =>
      void investigationApi.get(id).then((inv) => {
        const c = current.current;
        if (!c.existing) return;
        if (c.status === c.existing.status) setStatus(inv.status);
        if (c.outcome === c.existing.outcome) setOutcome(inv.outcome);
        if (c.reply === c.existing.reply && inv.reply !== c.reply) {
          setReply(inv.reply);
          setReplyTone(inv.tone || "lei");
          setReplyEdited(false);
        }
        setExisting(inv);
      }, () => {});
    window.addEventListener(INVESTIGATIONS_CHANGED, reload);
    return () => window.removeEventListener(INVESTIGATIONS_CHANGED, reload);
  }, [existing?.id]);

  const srv = servers.find((s) => s.id === server);
  // The tone used with this customer last time, until chosen here.
  useEffect(() => {
    if (toneTouched) return;
    setTone(rememberedTone(srv) ?? "lei");
  }, [srv, toneTouched]);
  // Still waiting (a colleague may have taken it since the mail was chosen): else not linked.
  const liveThreadRequest = threadRequest ? (helpdesk.find((r) => r.id === threadRequest.id && r.status === "attesa") ?? null) : null;
  const linkedRequest = request ?? liveThreadRequest ?? (existing?.request ? (helpdesk.find((r) => r.id === existing.request) ?? null) : null);
  const mailLink = gmail ? gmailLink(gmail) : linkedRequest ? gmailSearch(linkedRequest) : null;
  const apps = useMemo(() => (srv ? laravelApps(srv, conns.filter((c) => c.serverId === srv.id)) : []), [srv, conns]);
  // The app named in the report (one only), until the user chooses.
  useEffect(() => {
    if (appTouched || apps.length < 2) return;
    const words = new Set(`${title} ${text}`.toLowerCase().split(/[^a-z0-9_-]+/));
    const named = apps.filter((a) => words.has(a.name.toLowerCase()));
    setApp(named.length === 1 && named[0] !== apps[0] ? named[0].path : "");
  }, [title, text, apps, appTouched]);
  const braveState = useBrave();
  useEffect(() => {
    void agentApi
      .detectLocal()
      .catch(() => null)
      .then(setMacClaude);
  }, []);
  // Agents on the chosen server.
  useEffect(() => {
    setAgents(null);
    if (!srv?.agents) return;
    let alive = true;
    void agentApi
      .detect(srv.id)
      .catch(() => Object.keys(NAMES).map((agent) => ({ agent, version: null })))
      .then((l) => {
        if (!alive) return;
        setAgents(l);
        const server = (() => {
          try {
            return localStorage.getItem(WHERE_KEY) === "server";
          } catch {
            return false;
          }
        })();
        // Claude Code del Mac unless the user picked the server, or it is not installed.
        setAgent((cur) => cur || (!server && macClaude !== null ? MAC : "") || l.find((a) => a.version)?.agent || l[0]?.agent || "");
      });
    return () => {
      alive = false;
    };
  }, [srv?.id, srv?.agents]); // eslint-disable-line react-hooks/exhaustive-deps

  // Claude Code not found on the Mac (the check may answer after the server's): fall back.
  useEffect(() => {
    if (macClaude === null && agent === MAC && agents) setAgent(agents.find((a) => a.version)?.agent || agents[0]?.agent || "");
  }, [macClaude, agents]); // eslint-disable-line react-hooks/exhaustive-deps

  // What the agent gets: masked automatically until the user corrects it.
  useEffect(() => {
    if (sentEdited) return;
    if (!mask) return setSent(text);
    const t = window.setTimeout(() => void investigationApi.mask(text).then(setSent, () => {}), 250);
    return () => window.clearTimeout(t);
  }, [text, mask, sentEdited]);

  const addFiles = useCallback(async (files: File[]) => {
    const ok = files.filter((f) => f.type.startsWith("image/") || f.type === "application/pdf");
    if (!ok.length) return;
    const read = await Promise.all(ok.map(readFile));
    setShots((s) => addShots(s, read));
    setShotsDirty(true);
  }, []);

  // Files dragged from the Finder: the window gets their paths (the HTML drop sees no files).
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    const inside = (x: number, y: number) => elementAtDrop(x, y, root.current) != null;
    try {
      getCurrentWebview()
        .onDragDropEvent((ev) => {
          const p = ev.payload;
          if (p.type === "enter" || p.type === "over") setDropping(inside(p.position.x, p.position.y));
          else if (p.type === "leave") setDropping(false);
          else if (p.type === "drop") {
            setDropping(false);
            if (!inside(p.position.x, p.position.y)) return;
            void (async () => {
              const read: Shot[] = [];
              for (const path of p.paths) {
                try {
                  read.push(await investigationApi.readLocal(path));
                } catch (e) {
                  setError(toAppError(e).message);
                }
              }
              if (read.length) {
                setShots((s) => addShots(s, read));
                setShotsDirty(true);
              }
            })();
          }
        })
        .then((u) => (cancelled ? u() : (unlisten = u)))
        .catch(() => {});
    } catch {
      /* not running inside Tauri */
    }
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const onPaste = (e: React.ClipboardEvent) => {
    const files = [...e.clipboardData.items].filter((i) => i.kind === "file").map((i) => i.getAsFile()).filter((f): f is File => !!f);
    if (files.some((f) => f.type.startsWith("image/"))) {
      e.preventDefault();
      void addFiles(files.map((f, i) => (f.name && f.name !== "image.png" ? f : new File([f], `incollato-${Date.now()}-${i + 1}.png`, { type: f.type }))));
    }
  };

  /** A thread from Gmail into the report: at once as the rules left it, then cleaned by Claude
   *  (signatures cut, useless images left out) unless the text was changed meanwhile. */
  const applyThread = (t: GmailThread) => {
    const fresh: Shot[] = t.images.map((i) => ({ name: i.name, mime: i.mime, dataUrl: i.dataUrl, discarded: i.discarded ?? undefined }));
    setText(t.text);
    setSentEdited(false);
    setShots(fresh);
    setShotsDirty(true);
    setGmail(t.id);
    if (!request) setThreadRequest(requestOfThread(helpdeskRef.current, t.messageIds ?? []));
    const ruled = fresh.filter((s) => s.discarded).length;
    // Back to the mail as it came: the whole text, the images as the rules left them (within 12).
    const base: CleanInfo = { busy: true, signatures: 0, discarded: ruled, notices: !!t.original && t.original !== t.text, original: { text: t.original || t.text, shots: fresh } };
    setClean(base);
    void googleApi.clean(t).then(
      (c) => {
        if (c.text === null) return setClean(ruled || base.notices ? { ...base, busy: false } : null);
        const full = c.text + (t.skipped.length ? `\n\n(Allegati non inclusi: ${t.skipped.join(", ")})` : "");
        setText((cur) => (cur === t.text ? full : cur));
        setShots((cur) => cur.map((s) => (fresh.indexOf(s) >= 0 && c.discard[fresh.indexOf(s)] && !s.discarded ? { ...s, discarded: c.discard[fresh.indexOf(s)]! } : s)));
        setClean({ ...base, busy: false, signatures: c.signatures, discarded: ruled + c.discard.filter(Boolean).length });
      },
      (e) => setClean({ ...base, busy: false, failed: toAppError(e).message }),
    );
  };

  const fromGmail = async (t: GmailThread, own: string | null) => {
    if (
      (text.trim() || shots.length) &&
      !(await confirmDialog({ title: "Sostituire la segnalazione?", body: "Testo e screenshot dell'indagine vengono sostituiti con quelli della mail.", confirmLabel: "Sostituisci" }))
    )
      return;
    setPicking(false);
    setTitle(t.subject);
    applyThread(t);
    // The customer: the first sender outside our own domain.
    const ownDomain = own?.split("@")[1]?.toLowerCase();
    const domain = t.senders.map((a) => a.split("@")[1]?.toLowerCase()).find((d) => d && d !== ownDomain) ?? null;
    setMailDomain(domain);
    const known = domain ? (servers.find((s) => s.mailDomains?.includes(domain))?.id ?? loadDomains()[domain]) : undefined;
    if (!server && known && servers.some((s) => s.id === known)) setServer(known);
  };

  const kept = shots.filter((s) => !s.discarded);
  const changedMasks = useMemo(() => (mask && sent !== text ? (sent.match(/•/g) ? true : false) : false), [mask, sent, text]);

  const save = async () => {
    if (!server) throw new Error("Scegli il server");
    if (!text.trim() && !kept.length) throw new Error("Incolla la segnalazione del cliente o aggiungi uno screenshot");
    const inv = await investigationApi.save({
      id: existing?.id ?? null,
      serverId: server,
      title,
      text,
      mask,
      sentText: sent,
      guide,
      // Unchanged here: what an agent (or a colleague) wrote meanwhile stays.
      status: existing && status === existing.status ? null : status,
      outcome: existing && outcome === existing.outcome ? null : outcome,
      reply: existing && reply === existing.reply ? null : reply,
      // The one shown (maybe remembered for the customer), unless it is the saved one.
      tone: !existing || tone !== (existing.tone || "lei") ? tone : null,
      images: shotsDirty || !existing ? kept.map((s) => ({ name: s.name, mime: s.mime, data: s.dataUrl })) : null,
      gmailThread: gmail,
      request: linkedRequest?.id ?? null,
      app: apps.length > 1 ? app : existing ? null : "",
    });
    const target = servers.find((s) => s.id === server);
    // Also on a second server of the same customer (prod and test): Claude chooses among them.
    if (mailDomain && target) void learnDomain(target, mailDomain);
    const toLink = request ?? liveThreadRequest;
    if (toLink && !existing?.request)
      await helpdeskApi.update(toLink.id, "link", inv.id).then(putHelpRequest, (e) => notify(`Richiesta di assistenza: ${toAppError(e).message}`, "warn"));
    setExisting(inv);
    setShotsDirty(false);
    if (srv && toneTouched) rememberTone(srv, tone);
    try {
      // Only a guide changed here: an old investigation's own guide is not a choice for the next ones.
      if (!existing || guide !== existing.guide) {
        if (guide.trim() && guide !== defaultGuide) localStorage.setItem(GUIDE_KEY, guide);
        else localStorage.removeItem(GUIDE_KEY);
      }
    } catch {
      /* not remembered */
    }
    return inv;
  };

  const run = async (what: string, f: () => Promise<void>) => {
    setBusy(what);
    setError(null);
    try {
      await f();
    } catch (e) {
      setError(e instanceof Error ? e.message : toAppError(e).message);
    } finally {
      setBusy(null);
    }
  };

  const launch = () =>
    run("launch", async () => {
      if (!srv) throw new Error("Scegli il server");
      if (!srv.agents) throw new Error(`L'accesso degli agenti è spento per «${srv.name}»: attivalo in Server → Agenti`);
      if (!agent) throw new Error("Nessun agente trovato sul server");
      if (agent === MAC) {
        if (macClaude === null) throw new Error("Claude Code non è installato su questo Mac (o non è nel PATH della shell di login)");
        const sudo = !!braveOn(braveState, srv.id);
        const ok = await confirmDialog({
          title: `Claude Code del Mac su «${srv.name}»`,
          body: `Claude Code parte nel terminale di Questo Mac, in una cartella vuota, senza shell né accesso ai file del Mac. Legge la segnalazione${kept.length ? ` e ${kept.length} screenshot` : ""} da Skipper, che non li scrive da nessuna parte, e raggiunge il server solo con gli strumenti di Skipper.\n\nI comandi sul server che non sono semplici letture vanno approvati qui e finiscono nel registro. ${sudo ? "\n\nSudo senza password è ATTIVO: i comandi approvati possono girare come root." : ""}${srv.production ? "\n\nÈ un server di PRODUZIONE." : ""}`,
          confirmLabel: "Avvia Claude Code",
          danger: srv.production || sudo,
        });
        if (!ok) return;
        const inv = await save();
        const l = await investigationApi.launchLocal(inv.id);
        window.dispatchEvent(new Event("connector:agent-started"));
        navigate({ type: "terminal", connId: LOCAL_ID, command: l.command, agentSession: l.id, firstMessage: l.firstMessage ?? undefined, braveServer: inv.serverId, title: agentTabTitle(srv.name) });
        onClose();
        return;
      }
      const name = NAMES[agent] ?? agent;
      if (
        srv.production &&
        !(await confirmProd({
          action: `Avviare ${name} per questa indagine`,
          target: srv.name,
          detail: `Il brief${kept.length ? ` e ${kept.length} screenshot` : ""} vanno sul server in una cartella leggibile solo dal tuo utente (cancellata alla fine), l'agente legge le risorse in sola lettura e ogni modifica passa da te.`,
          button: "Avvia l'agente",
        }))
      )
        return;
      const inv = await save();
      const l = await investigationApi.launch(inv.id, agent);
      navigate({ type: "terminal", connId: inv.serverId, command: l.command, agentSession: l.id, firstMessage: l.firstMessage ?? undefined, title: agentTabTitle(srv.name) });
      onClose();
    });

  const remove = () =>
    run("delete", async () => {
      if (!existing) return;
      const team = existing.published && !!srv?.share;
      if (
        !(await confirmDialog({
          title: "Eliminare l'indagine?",
          body: `«${existing.title}»: segnalazione, screenshot e storia vengono cancellati da Skipper${team ? ", anche per tutto il team (il server è condiviso)" : ""}.`,
          confirmLabel: "Elimina",
          danger: true,
        }))
      )
        return;
      await investigationApi.remove(existing.id);
      window.dispatchEvent(new Event(INVESTIGATIONS_CHANGED));
      onClose();
    });

  const chooseTone = (t: ReplyTone) => {
    setTone(t);
    setToneTouched(true);
    if (srv) rememberTone(srv, t);
  };

  const copyReply = async () => {
    await navigator.clipboard.writeText(reply.trim());
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  };

  const regenerate = () =>
    run("reply", async () => {
      if (!existing) return;
      if (replyEdited && reply.trim() && !(await confirmDialog({ title: "Sostituire la bozza?", body: "Hai modificato la bozza a mano: Claude la riscrive con la formalità scelta e le tue modifiche si perdono.", confirmLabel: "Rigenera" }))) return;
      const text = await investigationApi.reply(existing.id, tone, outcome === existing.outcome ? null : outcome, reply);
      setReply(text);
      setReplyTone(tone);
      setReplyEdited(false);
    });

  const label = "mb-1 block text-xs font-semibold text-zinc-500 uppercase";
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50" onPaste={onPaste}>
      <div
        ref={root}
        role="dialog"
        aria-label="Indagine"
        className={`anim-pop flex max-h-[94vh] w-[920px] max-w-[calc(100vw-32px)] flex-col rounded-lg border bg-white shadow-xl dark:bg-zinc-900 ${dropping ? "ring-4 ring-violet-400" : ""} ${srv?.production ? "border-red-500" : "border-zinc-200 dark:border-zinc-800"}`}
        onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => {
          e.preventDefault();
          void addFiles([...e.dataTransfer.files]);
        }}
      >
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <Search className="size-5 text-violet-600" />
          <div className="flex-1 font-semibold">
            {existing ? "Indagine" : "Nuova indagine"}
            {existing?.remote && existing.by && <span className="ml-2 text-xs font-normal text-zinc-500">aperta da {existing.by}</span>}
          </div>
          {existing && (
            <select className="field w-auto py-0.5 text-xs" value={status} onChange={(e) => setStatus(e.target.value as "aperta" | "chiusa")}>
              <option value="aperta">aperta</option>
              <option value="chiusa">chiusa</option>
            </select>
          )}
          <button className="rounded p-1 hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={onClose} title="Chiudi">
            <X className="size-4" />
          </button>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4 text-sm">
          <div className="mb-3 grid gap-3 sm:grid-cols-[1fr_2fr]">
            <div>
              <span className={label}>Server</span>
              <ServerSelect
                connections={servers}
                value={server}
                placeholder="Scegli…"
                note={(s) => (s.agents ? undefined : "agenti spenti")}
                onChange={(id) => {
                  setServer(id);
                  setApp("");
                }}
              />
              {apps.length > 1 && (
                <>
                  <span className={`${label} mt-2`}>App Laravel</span>
                  <select
                    className="field"
                    value={app || apps[0].path}
                    onChange={(e) => {
                      setApp(e.target.value === apps[0].path ? "" : e.target.value);
                      setAppTouched(true);
                    }}
                    aria-label="App Laravel"
                    title="La cartella in cui parte l'agente e dei log che guarda per primi; con «Tutte le app» guarda i log di ognuna e può proporre file in tutte">
                    <option value={ALL_APPS}>Tutte le app (non so quale)</option>
                    {apps.map((a) => (
                      <option key={a.path} value={a.path}>
                        {a.name} · {a.path}
                      </option>
                    ))}
                  </select>
                </>
              )}
            </div>
            <div>
              <span className={label}>Titolo</span>
              <input className="field" value={title} onChange={(e) => setTitle(e.target.value)} placeholder="Dalla prima riga della segnalazione, se vuoto" />
            </div>
          </div>

          <div className="mb-1 flex items-center gap-3">
            <span className="text-xs font-semibold text-zinc-500 uppercase">Segnalazione del cliente</span>
            <span className="flex-1" />
            {gmail && (
              <button className="flex items-center gap-1 text-xs text-sky-600 hover:underline" onClick={() => void openUrl(gmailLink(gmail))} title="Apre il thread di Gmail nel browser">
                <ExternalLink className="size-3.5" /> Apri in Gmail
              </button>
            )}
            <button className="flex items-center gap-1 text-xs text-sky-600 hover:underline" onClick={() => setPicking(true)} title="Scegli la mail del cliente: oggetto, messaggi e screenshot finiscono nell'indagine">
              <Mail className="size-3.5" /> Da Gmail…
            </button>
          </div>
          {request && (
            <p className="mb-1 text-[11px] text-zinc-500">
              Dalla richiesta di {request.from || request.fromDomain} a helpdesk{request.summary ? `: ${request.summary}` : ""}.{" "}
              {findingMail ? "Cerco la mail in Gmail…" : gmail ? "Testo e screenshot dalla tua casella." : "Mail non trovata nella tua casella: c'è il testo mascherato della richiesta."}
            </p>
          )}
          {existing?.remote && <p className="mb-1 text-[11px] text-zinc-500">Aperta da un collega: qui c'è la segnalazione com'è arrivata all'agente; il testo originale resta sul suo Mac.</p>}
          {clean && (
            <p className="mb-1 flex flex-wrap items-center gap-x-2 text-[11px] text-zinc-500" data-mail-clean>
              {clean.busy ? (
                <>
                  <Loader2 className="size-3 animate-spin" /> Claude ripulisce la mail: firme e immagini che non servono…
                </>
              ) : (
                <span>
                  {clean.failed
                    ? `Pulizia con Claude non riuscita (${clean.failed}): tolti solo avvisi legali e loghi riconosciuti dalle regole.`
                    : [clean.notices ? "Tolti avvisi legali e righe automatiche" : "", clean.signatures ? `Tolte ${clean.signatures === 1 ? "una firma" : `${clean.signatures} firme`}` : "", clean.discarded ? `${clean.discarded === 1 ? "un'immagine scartata" : `${clean.discarded} immagini scartate`} (in fondo agli screenshot, si rimettono)` : ""].filter(Boolean).join(" · ") || "Niente da togliere."}
                </span>
              )}
              {!clean.busy && (clean.signatures > 0 || clean.discarded > 0 || clean.notices || clean.failed) && (
                <button
                  className="text-sky-600 hover:underline"
                  onClick={() => {
                    setText(clean.original.text);
                    setShots(clean.original.shots);
                    setShotsDirty(true);
                    setClean(null);
                  }}
                  title="Testo e immagini come arrivati da Gmail"
                >
                  Ripristina la mail originale
                </button>
              )}
            </p>
          )}
          <textarea className="field mb-3 h-36 resize-y" value={text} onChange={(e) => setText(e.target.value)} placeholder="Incolla qui la mail del cliente. Gli screenshot si incollano (⌘V) o si trascinano in questa finestra." />

          <span className={label}>Screenshot {dropping && <span className="ml-1 font-normal text-violet-600 normal-case">rilascia per aggiungere</span>}</span>
          <div className="mb-3 flex flex-wrap gap-2">
            {shots
              .map((s, i) => ({ s, i }))
              .sort((a, b) => Number(!!a.s.discarded) - Number(!!b.s.discarded))
              .map(({ s, i }) => (
                <div
                  key={i}
                  className={`group relative size-24 overflow-hidden rounded border ${s.discarded ? "border-dashed border-zinc-300 dark:border-zinc-600" : "border-zinc-200 dark:border-zinc-700"}`}
                  title={s.discarded ? `${s.name}: scartata (${s.discarded}), non va all'agente` : s.name}
                  data-shot={s.discarded ? "scartata" : "tenuta"}
                >
                  {s.mime.startsWith("image/") ? <img src={s.dataUrl} alt={s.name} className={`size-full cursor-zoom-in object-cover ${s.discarded ? "opacity-30 grayscale" : ""}`} onClick={() => setZoom(s)} /> : <span className="flex size-full items-center justify-center p-1 text-center text-[10px] break-all">{s.name}</span>}
                  {s.discarded ? (
                    <>
                      <span className="pointer-events-none absolute inset-x-0 top-0 truncate bg-white/80 px-1 text-[9px] text-zinc-600 dark:bg-zinc-900/80 dark:text-zinc-300">{s.discarded}</span>
                      <button
                        className="absolute inset-x-1 bottom-1 rounded bg-sky-600 px-1 text-[10px] text-white hover:bg-sky-700 disabled:opacity-50"
                        disabled={kept.length >= MAX_SHOTS}
                        onClick={() => {
                          setShots((x) => x.map((y, j) => (j === i ? { ...y, discarded: undefined } : y)));
                          setShotsDirty(true);
                        }}
                        title={kept.length >= MAX_SHOTS ? `Al massimo ${MAX_SHOTS} screenshot: scartane prima un altro` : "Rimetti l'immagine: va anche all'agente"}
                      >
                        Rimetti
                      </button>
                    </>
                  ) : (
                    <button
                      className="absolute top-0.5 right-0.5 rounded bg-black/60 p-0.5 text-white opacity-0 group-hover:opacity-100"
                      onClick={() => {
                        setShots((x) => (gmail ? x.map((y, j) => (j === i ? { ...y, discarded: "tolta da te" } : y)) : x.filter((_, j) => j !== i)));
                        setShotsDirty(true);
                      }}
                      title={gmail ? "Scarta (resta in fondo, si rimette)" : "Togli"}
                    >
                      <X className="size-3" />
                    </button>
                  )}
                </div>
              ))}
            <button className="flex size-24 flex-col items-center justify-center gap-1 rounded border border-dashed border-zinc-300 text-xs text-zinc-500 hover:border-violet-400 dark:border-zinc-700" onClick={() => fileInput.current?.click()}>
              <ImagePlus className="size-5" /> Aggiungi
            </button>
            <input
              ref={fileInput}
              type="file"
              multiple
              accept="image/*,application/pdf"
              className="hidden"
              onChange={(e) => {
                void addFiles([...(e.target.files ?? [])]);
                e.target.value = "";
              }}
            />
          </div>

          <div className="mb-1 flex items-center gap-2">
            <span className="text-xs font-semibold text-zinc-500 uppercase">Cosa riceve l'agente</span>
            <label className="ml-2 flex items-center gap-1 text-xs">
              <input
                type="checkbox"
                checked={mask}
                onChange={(e) => {
                  setMask(e.target.checked);
                  setSentEdited(false);
                }}
              />
              <ShieldCheck className="size-3.5 text-emerald-600" /> Maschera i dati personali
            </label>
            {sentEdited && (
              <button className="text-[11px] text-sky-600 hover:underline" onClick={() => setSentEdited(false)}>
                rigenera dal testo
              </button>
            )}
            <span className="flex-1" />
            {changedMasks && <span className="text-[11px] text-emerald-700 dark:text-emerald-400">email, telefoni, codici fiscali e IBAN mascherati</span>}
          </div>
          <textarea
            className="field mb-1 h-28 resize-y font-mono text-xs"
            value={sent}
            onChange={(e) => {
              setSent(e.target.value);
              setSentEdited(true);
            }}
          />
          <p className="mb-3 text-[11px] text-zinc-500">Va al fornitore del modello insieme agli screenshot (che partono come sono). Correggi qui nomi o altri dati da togliere.</p>

          <button className="mb-1 flex items-center gap-1 text-xs font-semibold text-zinc-500 uppercase" onClick={() => setShowGuide(!showGuide)}>
            {showGuide ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />} Istruzioni per l'agente
          </button>
          {showGuide && (
            <div className="mb-3">
              <textarea className="field h-48 resize-y text-xs" value={guide} onChange={(e) => setGuide(e.target.value)} />
              <p className="mt-1 text-[11px] text-zinc-500">
                Come indagare: restano per le prossime indagini.{" "}
                {guide !== defaultGuide && (
                  <button className="text-sky-600 hover:underline" onClick={() => setGuide(defaultGuide)}>
                    ripristina quelle di serie
                  </button>
                )}
              </p>
            </div>
          )}

          {!existing && (
            <div className="mb-3 flex flex-wrap items-center gap-2">
              <span className="text-xs font-semibold text-zinc-500 uppercase">Risposta al cliente</span>
              <TonePills tone={tone} onChange={chooseTone} />
              <span className="text-[11px] text-zinc-500">
                l'agente scrive la bozza con questa formalità; Skipper la ricorda per {srv?.group.trim() ? `«${srv.group.trim()}»` : "il cliente"}
                {liveThreadRequest ? ` · la richiesta di assistenza «${liveThreadRequest.title}» si collega all'indagine` : ""}
              </span>
            </div>
          )}
          {existing && (
            <>
              <div className="mb-1 flex items-center gap-2">
                <span className="text-xs font-semibold text-zinc-500 uppercase">Esito</span>
                <span className="flex-1" />
                <button className="flex items-center gap-1 text-xs text-sky-600 hover:underline" onClick={() => openBraveReport(existing.serverId)} title="Comandi, approvazioni e riassunto dell'agente dell'ultimo intervento sul server, da mandare al cliente">
                  <FileText className="size-3.5" /> Rapporto d'intervento
                </button>
              </div>
              <textarea className="field mb-3 h-20 resize-y" value={outcome} onChange={(e) => setOutcome(e.target.value)} placeholder="Causa trovata, prove, cosa è stato corretto o cosa resta da fare…" />
              <div className="mb-1 flex flex-wrap items-center gap-2">
                <span className="text-xs font-semibold text-zinc-500 uppercase">Risposta al cliente</span>
                <TonePills tone={tone} onChange={chooseTone} />
                <span className="flex-1" />
                <button
                  className={`flex items-center gap-1 text-xs hover:underline disabled:opacity-50 ${reply.trim() && tone !== replyTone ? "font-semibold text-violet-600" : "text-sky-600"}`}
                  onClick={() => void regenerate()}
                  disabled={!!busy || (!outcome.trim() && !reply.trim())}
                  title={!outcome.trim() && !reply.trim() ? "Scrivi prima l'esito: la bozza parte da lì" : "Claude scrive la bozza dalla segnalazione e dall'esito, con la formalità scelta"}
                >
                  {busy === "reply" ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />} {reply.trim() ? "Rigenera" : "Genera la bozza"}
                </button>
                <button className="flex items-center gap-1 text-xs text-sky-600 hover:underline disabled:opacity-50" onClick={() => void copyReply()} disabled={!reply.trim()} title="Copia la bozza negli appunti">
                  {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />} {copied ? "Copiata" : "Copia"}
                </button>
                {mailLink && (
                  <button
                    className="flex items-center gap-1 text-xs text-sky-600 hover:underline disabled:opacity-50"
                    onClick={() => void copyReply().then(() => openUrl(mailLink))}
                    disabled={!reply.trim()}
                    title={gmail ? "Copia la bozza e apre la conversazione in Gmail: rispondi e incolla" : "Copia la bozza e cerca in Gmail la mail della richiesta di assistenza: rispondi e incolla"}
                  >
                    <Mail className="size-3.5" /> Copia e apri in Gmail
                  </button>
                )}
              </div>
              <textarea
                className="field mb-1 h-32 resize-y"
                value={reply}
                onChange={(e) => {
                  setReply(e.target.value);
                  setReplyEdited(true);
                }}
                placeholder="La bozza della mail per il cliente: la scrive l'agente alla chiusura, oppure «Genera la bozza»."
              />
              <p className="mb-3 text-[11px] text-zinc-500">
                {reply.trim() && tone !== replyTone ? `Scritta dando del ${replyTone}: «Rigenera» per riscriverla dando del ${tone}. ` : ""}
                {linkedRequest
                  ? linkedRequest.status === "risolta"
                    ? `Richiesta di assistenza «${linkedRequest.title}»: risolta.`
                    : `Richiesta di assistenza «${linkedRequest.title}»${linkedRequest.takenBy ? ` (presa da ${linkedRequest.takenBy})` : ""}: si segna risolta per tutti quando chiudi l'indagine.`
                  : ""}
              </p>
              {existing.events.length > 0 && (
                <>
                  <span className={label}>Storia</span>
                  <ul className="mb-2 text-xs text-zinc-600 dark:text-zinc-400">
                    {existing.events.map((e, i) => (
                      <li key={i} className="flex gap-2 py-0.5">
                        <span className="shrink-0 text-zinc-400 tabular-nums">{new Date(e.at).toLocaleString("it", { dateStyle: "short", timeStyle: "short" })}</span>
                        <span className="break-words select-text">{e.text}</span>
                      </li>
                    ))}
                  </ul>
                </>
              )}
            </>
          )}
        </div>
        {error && <p className="mx-5 mb-2 rounded bg-red-50 px-3 py-2 text-xs whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
        <footer className="flex flex-wrap items-center gap-2 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
          {existing && (
            <button className="btn" onClick={() => void remove()} disabled={!!busy} title="Elimina l'indagine da Skipper">
              <Trash2 className="size-4" />
            </button>
          )}
          <button className="text-xs text-sky-600 hover:underline" onClick={() => openHelp("agenti")}>
            Come funziona…
          </button>
          {request && !existing && (
            <button
              className="btn"
              disabled={!!busy}
              title="Libera la richiesta: torna in attesa per tutti"
              onClick={() =>
                void run("release", async () => {
                  putHelpRequest(await helpdeskApi.update(request.id, "release"));
                  onClose();
                })
              }
            >
              Lascia
            </button>
          )}
          <span className="flex-1" />
          {srv && !srv.agents ? (
            <span className="text-xs text-amber-700 dark:text-amber-400">Accesso degli agenti spento per questo server (Server → Agenti)</span>
          ) : (
            srv && (
              <select
                className="field w-auto"
                value={agent}
                onChange={(e) => {
                  setAgent(e.target.value);
                  try {
                    localStorage.setItem(WHERE_KEY, e.target.value === MAC ? "mac" : "server");
                  } catch {
                    /* not remembered */
                  }
                }}
                disabled={!agents}
              >
                {!agents && <option>ricerca degli agenti…</option>}
                {agents && (
                  <optgroup label="Su questo Mac">
                    <option value={MAC} disabled={macClaude === null}>
                      Claude Code del Mac {macClaude === null ? "· non trovato" : macClaude ? `· ${macClaude.replace(/\s*\(Claude Code\)$/, "")}` : ""}
                    </option>
                  </optgroup>
                )}
                {agents && (
                  <optgroup label="Sul server">
                    {agents.map((a) => (
                      <option key={a.agent} value={a.agent}>
                        {NAMES[a.agent] ?? a.agent} {a.version ? `· ${a.version}` : "· non trovato"}
                      </option>
                    ))}
                  </optgroup>
                )}
              </select>
            )
          )}
          <button
            className="btn"
            disabled={!!busy}
            onClick={() =>
              void run("save", async () => {
                await save();
                window.dispatchEvent(new Event(INVESTIGATIONS_CHANGED));
                onClose();
              })
            }
          >
            {busy === "save" && <Loader2 className="size-4 animate-spin" />} Salva
          </button>
          <button className={`btn ${srv?.production ? "btn-danger" : "btn-primary"}`} disabled={!!busy || !srv?.agents || !agent} onClick={() => void launch()}>
            {busy === "launch" ? <Loader2 className="size-4 animate-spin" /> : <Bot className="size-4" />} Avvia {agent ? agentName(agent) : "l'agente"}
          </button>
        </footer>
      </div>
      {picking && <GmailPicker onPick={(t, own) => void fromGmail(t, own)} onClose={() => setPicking(false)} />}
      {zoom && (
        <div className="fixed inset-0 z-[60] flex cursor-zoom-out items-center justify-center bg-black/80 p-6" onClick={() => setZoom(null)}>
          <img src={zoom.dataUrl} alt={zoom.name} className="max-h-full max-w-full rounded shadow-2xl" />
        </div>
      )}
    </div>
  );
}

/** The investigations of a server (its «Panoramica»), newest first. */
export function InvestigationList({ serverId }: { serverId: string }) {
  const [list, setList] = useState<Investigation[] | null>(null);
  const [mineOnly, setMineOnly] = useState(false);
  useEffect(() => {
    const load = () => void investigationApi.list(serverId).then(setList, () => setList([]));
    load();
    window.addEventListener(INVESTIGATIONS_CHANGED, load);
    window.addEventListener("connector:agent-started", load);
    return () => {
      window.removeEventListener(INVESTIGATIONS_CHANGED, load);
      window.removeEventListener("connector:agent-started", load);
    };
  }, [serverId]);
  if (!list) return null;
  const team = list.some((i) => i.remote);
  const shown = team && mineOnly ? list.filter((i) => !i.remote) : list;
  return (
    <section>
      <div className="mb-2 flex items-center gap-2">
        <h2 className="font-semibold">Indagini</h2>
        <span className="text-xs text-zinc-500">segnalazioni dei clienti affidate a un agente</span>
        <div className="flex-1" />
        {team && (
          <label className="flex items-center gap-1 text-xs text-zinc-500" title="Sul server condiviso ci sono anche le indagini dei colleghi">
            <input type="checkbox" checked={mineOnly} onChange={(e) => setMineOnly(e.target.checked)} /> Solo le mie
          </label>
        )}
        <button className="text-xs text-sky-600 hover:underline" onClick={() => openAssistance({ server: serverId, period: 0 })} title="Le indagini e le richieste di questo server in Assistenza, con i filtri">
          Tutte…
        </button>
        <button className="btn" onClick={() => openInvestigation({ serverId })}>
          <Search className="size-4" /> Nuova indagine
        </button>
      </div>
      {list.length === 0 ? (
        <p className="text-xs text-zinc-500">Nessuna indagine. Con «Nuova indagine» incolli la mail del cliente e gli screenshot, e l'agente parte sul server già con tutto quello che serve.</p>
      ) : (
        <ul className="divide-y divide-zinc-100 rounded-lg border border-zinc-200 dark:divide-zinc-800 dark:border-zinc-800">
          {shown.slice(0, 20).map((i) => (
            <li key={i.id}>
              <button className="flex w-full items-center gap-3 px-3 py-2 text-left hover:bg-zinc-50 dark:hover:bg-zinc-800/40" onClick={() => openInvestigation({ id: i.id })}>
                <span className={`size-2 shrink-0 rounded-full ${i.status === "chiusa" ? "bg-zinc-400" : "bg-violet-500"}`} title={i.status} />
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-medium">{i.title}</span>
                  <span className="block truncate text-xs text-zinc-500">
                    {new Date(i.created).toLocaleString("it", { dateStyle: "short", timeStyle: "short" })} · {i.status}
                    {i.remote && i.by ? ` · di ${i.by}` : ""}
                    {i.images.length ? ` · ${i.images.length} screenshot` : ""}
                    {i.outcome ? ` · ${i.outcome.split("\n")[0]}` : i.events.length ? ` · ${i.events[i.events.length - 1].text}` : ""}
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** Lei · Tu · Voi: how formal the reply to the customer is. */
function TonePills({ tone, onChange }: { tone: ReplyTone; onChange: (t: ReplyTone) => void }) {
  return (
    <div className="flex overflow-hidden rounded border border-zinc-300 text-xs dark:border-zinc-700" role="radiogroup" aria-label="Formalità della risposta">
      {TONES.map((t) => (
        <button
          key={t.id}
          role="radio"
          aria-checked={tone === t.id}
          className={`px-2 py-0.5 ${tone === t.id ? "bg-violet-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`}
          onClick={() => onChange(t.id)}
          title={t.title}
        >
          {t.label}
        </button>
      ))}
    </div>
  );
}
