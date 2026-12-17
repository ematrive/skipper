/**
 * Brave mode of a server: Claude Code on this Mac running commands on the server through
 * Skipper, and passwordless sudo switched on for a limited time with the sudo password.
 * `BraveButton` sits in the server's terminal; `openBrave` opens the same window from anywhere
 * (sidebar menu and flame, Panoramica, ⌘K); `BraveBar` shows, wherever the user is, the servers
 * where sudo is on, with the time left and «Revoca ora», and hosts those windows.
 */
import { useFloatSide } from "../../lib/webpages";
import { listen } from "@tauri-apps/api/event";
import { Bot, Fingerprint, Flame, GripVertical, Loader2, Minimize2, OctagonX, ShieldAlert, TimerReset, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { agentApi, api, braveApi, serverConn, sinlogApi, toAppError, type AgentEvent, type BraveScope, type BraveSettings, type BraveStatus, type ConnectionConfig } from "../../lib/api";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { openHelp } from "../../lib/help";
import { notify } from "../../lib/notify";
import { SecretInput } from "../../lib/SecretInput";
import { monitorApi } from "../../lib/monitor";
import { agentTabTitle, navigate } from "../../lib/nav";
import { LOCAL_ID } from "../local/LocalWorkspace";
import { BraveReportDialog } from "./BraveReport";
import { useBrave } from "../../lib/brave";

/** Opens the «rapporto d'intervento» of a server, wherever the user is (BraveBar hosts it). */
export const openBraveReport = (serverId: string) => window.dispatchEvent(new CustomEvent("connector:brave-report", { detail: serverId }));

/** Opens the Brave window of a server, wherever the user is (BraveBar hosts it). */
export const openBrave = (serverId: string) => window.dispatchEvent(new CustomEvent("connector:brave-open", { detail: serverId }));

/** After a revocation: offer the report for the customer. */
export async function offerReport(serverId: string) {
  if (await confirmDialog({ title: "sudo senza password revocato", body: "Vuoi preparare il rapporto d'intervento da mandare al cliente? (comandi, approvazioni e riassunto dell'agente)", confirmLabel: "Apri il rapporto" })) openBraveReport(serverId);
}

const hm = (iso: string) => new Date(iso).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" });
const left = (iso: string, now: number) => {
  const ms = Math.max(0, Date.parse(iso) - now);
  const m = Math.floor(ms / 60_000);
  return m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m}:${String(Math.floor((ms % 60_000) / 1000)).padStart(2, "0")}`;
};
type BarState = { pos: { x: number; y: number } | null; collapsed: boolean };
const BAR_KEY = "connector.braveBar";
function loadBar(): BarState {
  try {
    const v = JSON.parse(localStorage.getItem(BAR_KEY) ?? "null");
    const p = v?.pos;
    const ok = p && p.x >= 0 && p.y >= 0 && p.x < window.innerWidth - 40 && p.y < window.innerHeight - 20;
    return { pos: ok ? { x: p.x, y: p.y } : null, collapsed: !!v?.collapsed };
  } catch {
    return { pos: null, collapsed: false };
  }
}
function saveBar(v: BarState) {
  try {
    localStorage.setItem(BAR_KEY, JSON.stringify(v));
  } catch {
    /* only a convenience */
  }
}
const DURATIONS = [15, 30, 60, 120, 240];
const TIMERS: Record<string, string> = { systemd: "timer di systemd", at: "comando at", sleep: "processo in attesa (non sopravvive a un riavvio)" };

function useNow(ms = 1000) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), ms);
    return () => window.clearInterval(t);
  }, [ms]);
  return now;
}

/** Moves the expiry; under «solo servizi» sudo needs the password again (the saved one, after
 *  Touch ID, when there is one). Null when cancelled. */
export async function extendGrant(s: BraveStatus, minutes: number): Promise<BraveStatus | null> {
  let password: string | undefined;
  if (s.scope === "services" && !(await sinlogApi.sudoSaved(s.serverId).catch(() => false))) {
    const v = await formDialog({
      title: `Prolunga di ${minutes} minuti`,
      body: "Con «solo servizi» sudo non può riscrivere la regola da solo: serve di nuovo la password sudo (usata una volta, non viene salvata).",
      fields: [{ name: "password", label: "Password sudo", secret: true }],
      confirmLabel: "Prolunga",
      danger: true,
    });
    if (!v?.password) return null;
    password = v.password;
  }
  return braveApi.extend(s.serverId, minutes, password);
}

/** «tutto» or «solo servizi: systemctl, journalctl…». */
export const scopeText = (s: BraveStatus) => (s.scope === "services" ? `solo servizi: ${s.commands.join(", ")}` : "tutti i comandi");

/** Starts Claude Code in the Mac's terminal, connected to the server through Skipper. */
export async function startOnMac(conn: ConnectionConfig, sudo: boolean): Promise<void> {
  const ok = await confirmDialog({
    title: `Claude Code del Mac su «${conn.name}»`,
    body: `Claude Code parte nel terminale di Questo Mac, in una cartella vuota, senza shell né accesso ai file del Mac: raggiunge il server solo con gli strumenti di Skipper.\n\nOgni comando che non è una semplice lettura va approvato qui; tutto finisce nel registro.${sudo ? "\n\nSudo senza password è ATTIVO: i comandi approvati possono girare come root." : ""}`,
    confirmLabel: "Avvia Claude Code",
    danger: conn.production || sudo,
  });
  if (!ok) return;
  const l = await agentApi.launchLocal(conn.id, conn.appPath);
  window.dispatchEvent(new Event("connector:agent-started"));
  navigate({ type: "terminal", connId: LOCAL_ID, command: l.command, agentSession: l.id, braveServer: conn.id, title: agentTabTitle(conn.name) });
}

/** «Agente su tutti i server»: Claude Code in the Mac's terminal, read-only on every server with agents on. */
export async function startFleet(): Promise<void> {
  const ok = await confirmDialog({
    title: "Agente su tutti i server (sola lettura)",
    body: "Claude Code parte nel terminale di Questo Mac, in una cartella vuota e senza shell, e legge attraverso Skipper i server con l'accesso degli agenti attivo: database, Redis, code, log, stato degli host, commit. Non può modificare nulla.\n\nLe chiamate sui server di produzione finiscono nel registro. Chiudendo la scheda del terminale l'accesso si interrompe.",
    confirmLabel: "Avvia Claude Code",
  });
  if (!ok) return;
  const l = await agentApi.launchFleet();
  navigate({ type: "terminal", connId: LOCAL_ID, command: l.command, agentSession: l.id, title: agentTabTitle("tutti i server") });
}

/** The «Brave» button of the server's terminal. */
export function BraveButton({ conn }: { conn: ConnectionConfig }) {
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState<BraveStatus | null>(null);
  useEffect(() => {
    // The server decides: a rule from another Mac or from before a restart is taken over (red bar,
    // revocations), an expired one left behind is removed.
    void braveApi.status(conn.id).then((s) => setActive(s.active ? s : null), () => {});
    const un = listen<AgentEvent>("agent-event", ({ payload: ev }) => {
      if (ev.type === "brave" && ev.status.serverId === conn.id) setActive(ev.status.active ? ev.status : null);
    });
    return () => void un.then((f) => f());
  }, [conn.id]);
  return (
    <>
      <button
        className={`btn px-2 py-0.5 text-xs ${active ? "border-red-500 bg-red-600 text-white hover:bg-red-700" : "text-red-700 dark:text-red-400"}`}
        onClick={() => setOpen(true)}
        title={active?.until ? `sudo senza password (modalità brave) attivo fino alle ${hm(active.until)}` : "Modalità brave: sudo senza password a tempo per Claude Code del Mac, per le emergenze"}
      >
        <Flame className="size-3.5" /> Brave{active?.until ? ` · ${hm(active.until)}` : ""}
      </button>
      {open && <BraveDialog conn={conn} onClose={() => setOpen(false)} />}
    </>
  );
}

function BraveDialog({ conn, onClose }: { conn: ConnectionConfig; onClose: () => void }) {
  const [st, setSt] = useState<BraveStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [reason, setReason] = useState("");
  const [minutes, setMinutes] = useState(60);
  const [confirmName, setConfirmName] = useState("");
  const [password, setPassword] = useState("");
  /** A sudo password is saved for the server: Touch ID instead of typing it. */
  const [sudoSaved, setSudoSaved] = useState(false);
  useEffect(() => {
    void sinlogApi.sudoSaved(conn.id).then(setSudoSaved, () => {});
  }, [conn.id]);
  const [scope, setScope] = useState<BraveScope>("all");
  const [prefs, setPrefs] = useState<BraveSettings | null>(null);
  const now = useNow();
  const user = conn.ssh?.user ?? "utente SSH";
  useEffect(() => {
    void braveApi.settings().then((p) => {
      setPrefs(p);
      setMinutes(DURATIONS.filter((m) => m <= p.maxTotalMinutes).reduce((a, m) => (m <= p.defaultMinutes ? m : a), 15));
    }, () => {});
  }, []);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setSt(await braveApi.status(conn.id));
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setLoading(false);
    }
  }, [conn.id]);
  useEffect(() => {
    void load();
    const un = listen<AgentEvent>("agent-event", ({ payload: ev }) => ev.type === "brave" && ev.status.serverId === conn.id && setSt(ev.status));
    return () => void un.then((f) => f());
  }, [conn.id, load]);

  const enable = async () => {
    setBusy(true);
    setError(null);
    try {
      setSt(await braveApi.enable(conn.id, password, minutes, reason.trim(), scope));
      setPassword("");
    } catch (e) {
      // A saved password the server refused was dropped: show the field again.
      void sinlogApi.sudoSaved(conn.id).then(setSudoSaved, () => {});
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };
  const revoke = async () => {
    setBusy(true);
    setError(null);
    try {
      setSt(await braveApi.disable(conn.id));
      onClose();
      void offerReport(conn.id);
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };
  const extend = async (m: number) => {
    if (!st) return;
    setBusy(true);
    setError(null);
    try {
      const r = await extendGrant(st, m);
      if (r) setSt(r);
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };
  const canEnable = reason.trim().length >= 3 && confirmName.trim() === conn.name && (sudoSaved || password.length > 0) && !busy;
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50" onMouseDown={(e) => e.target === e.currentTarget && !busy && onClose()}>
      <div role="dialog" aria-label="Modalità brave" className="anim-pop flex max-h-[92vh] w-[640px] max-w-[calc(100vw-32px)] flex-col rounded-lg border border-red-500 bg-white shadow-xl dark:bg-zinc-900">
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <Flame className="size-5 shrink-0 text-red-600" />
          <div className="min-w-0 flex-1">
            <div className="font-semibold">Modalità brave · {conn.name}</div>
            <div className="text-xs text-zinc-500">Per le emergenze: sudo senza password a tempo per Claude Code del Mac</div>
          </div>
          <button className="rounded p-1 hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={onClose} disabled={busy} aria-label="Chiudi">
            <X className="size-4" />
          </button>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4 text-sm">
          <section>
            <h3 className="mb-1 font-semibold">sudo senza password per {user}</h3>
            <p className="mb-2 text-xs text-zinc-500">
              Vale per Claude Code del Mac, che si avvia da qui quando sudo è attivo o dal menu <b>Agente</b> del Terminale: i comandi passano da Skipper e quelli che non sono semplici letture aspettano la tua approvazione.
            </p>
            {loading ? (
              <p className="flex items-center gap-2 text-xs text-zinc-500">
                <Loader2 className="size-3.5 animate-spin" /> Controllo sul server…
              </p>
            ) : st?.active ? (
              <div className="rounded border border-red-400 bg-red-50 px-3 py-2 dark:border-red-900 dark:bg-red-950/40">
                <p className="font-semibold text-red-700 dark:text-red-400">
                  ATTIVO{st.until ? ` fino alle ${hm(st.until)} (ancora ${left(st.until, now)})` : ""}
                </p>
                <p className="text-xs">Permessi: {scopeText(st)}</p>
                {st.reason && <p className="text-xs">Motivo: {st.reason}</p>}
                {st.by && <p className="text-xs text-zinc-500">Acceso da {st.by}</p>}
                {st.timer && <p className="text-xs text-zinc-500">Rimozione automatica sul server: {TIMERS[st.timer] ?? st.timer}</p>}
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  <button className="btn btn-danger" onClick={() => void revoke()} disabled={busy}>
                    {busy ? <Loader2 className="size-4 animate-spin" /> : <OctagonX className="size-4" />} Revoca ora
                  </button>
                  <button
                    className="btn"
                    onClick={() => {
                      onClose();
                      void startOnMac(conn, true).catch((e) => notify(`Claude Code del Mac: ${toAppError(e).message}`, "err"));
                    }}
                    disabled={busy}
                    title="Claude Code nel terminale di Questo Mac, collegato al server tramite Skipper"
                  >
                    <Bot className="size-4" /> Avvia Claude Code del Mac
                  </button>
                  {[15, 30].map((m) => (
                    <button key={m} className="btn" onClick={() => void extend(m)} disabled={busy} title={`Sposta la scadenza di ${m} minuti (al massimo ${prefs?.maxTotalMinutes ?? 240} minuti in tutto)`}>
                      <TimerReset className="size-4" /> +{m} min
                    </button>
                  ))}
                </div>
              </div>
            ) : (
              <>
                {st?.preexisting && (
                  <p className="mb-2 rounded border border-amber-400 bg-amber-50 px-3 py-2 text-xs text-amber-800 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-300">
                    {user} ha già sudo senza password per altre regole del server: Claude Code può usare sudo anche senza attivare nulla qui.
                  </p>
                )}
                <p className="mb-3 flex items-start gap-2 rounded border border-red-300 bg-red-50 px-3 py-2 text-xs text-red-800 dark:border-red-900 dark:bg-red-950/40 dark:text-red-300">
                  <ShieldAlert className="mt-0.5 size-4 shrink-0" />
                  <span>
                    Finché è attivo, <b>ogni processo di {user}</b> è root senza password, non solo Claude Code. Gli agenti avviati sul server vengono chiusi e non si possono riaprire. La regola si toglie da sola alla scadenza, con «Revoca ora», chiudendo la scheda di Claude Code o con «Interrompi accesso», e alla chiusura di Skipper.{" "}
                    <button className="underline" onClick={() => openHelp("agenti#modalita-brave")}>
                      Come funziona
                    </button>
                  </span>
                </p>
                <div className="grid grid-cols-6 gap-3">
                  <div className="col-span-6">
                    <label className="label">Motivo (resta nel file sul server e nel registro)</label>
                    <input className="field" value={reason} onChange={(e) => setReason(e.target.value)} placeholder="Es. disco pieno, nginx non riparte dopo l'aggiornamento" />
                  </div>
                  <div className="col-span-6">
                    <label className="label">Cosa permette sudo</label>
                    <div className="flex gap-2">
                      {(
                        [
                          ["all", "Tutto", "qualsiasi comando come root"],
                          ["services", "Solo servizi", (prefs?.services ?? []).map((c) => c.split("/").pop()!.replace(/\*$/, "")).filter((c, i, a) => a.indexOf(c) === i).join(", ")],
                        ] as const
                      ).map(([v, label, hint]) => (
                        <button key={v} type="button" onClick={() => setScope(v)} className={`flex-1 rounded border px-3 py-1.5 text-left text-xs ${scope === v ? "border-red-500 bg-red-50 dark:bg-red-950/40" : "border-zinc-300 hover:bg-zinc-50 dark:border-zinc-700 dark:hover:bg-zinc-800"}`}>
                          <b>{label}</b>
                          <span className="block truncate text-zinc-500">{hint}</span>
                        </button>
                      ))}
                    </div>
                    {scope === "services" && <p className="mt-1 text-xs text-zinc-500">Riduce gli errori ma non è una barriera: per esempio con «systemctl edit» o un pager si può comunque diventare root. Per prolungare servirà di nuovo la password. L'elenco si cambia nelle Impostazioni.</p>}
                  </div>
                  <div className="col-span-2">
                    <label className="label">Per</label>
                    <select className="field" value={minutes} onChange={(e) => setMinutes(Number(e.target.value))}>
                      {DURATIONS.filter((m) => m <= (prefs?.maxTotalMinutes ?? 240)).map((m) => (
                        <option key={m} value={m}>
                          {m < 60 ? `${m} minuti` : `${m / 60} ${m === 60 ? "ora" : "ore"}`}
                        </option>
                      ))}
                    </select>
                  </div>
                  <div className="col-span-4">
                    <label className="label">Scrivi «{conn.name}» per confermare</label>
                    <input className="field" value={confirmName} onChange={(e) => setConfirmName(e.target.value)} />
                  </div>
                  <div className="col-span-6">
                    {sudoSaved ? (
                      <p className="flex items-center gap-1.5 text-xs text-zinc-600 dark:text-zinc-400">
                        <Fingerprint className="size-4" /> Password sudo di {user} salvata per questo server: per attivare basta Touch ID.
                      </p>
                    ) : (
                      <>
                        <label className="label">Password sudo di {user} (usata una volta, non viene salvata)</label>
                        <SecretInput className="field" value={password} onChange={(e) => setPassword(e.target.value)} onKeyDown={(e) => e.key === "Enter" && canEnable && void enable()} />
                      </>
                    )}
                  </div>
                </div>
              </>
            )}
            {st?.note && <p className="mt-2 text-xs text-amber-700 dark:text-amber-400">{st.note}</p>}
          </section>
        </div>
        {error && <p className="mx-5 mb-2 rounded bg-red-50 px-3 py-2 text-xs whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
        <footer className="flex items-center gap-2 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <span className="flex-1 text-xs text-zinc-500">Attivazione, comandi e revoca finiscono nel registro, anche se il server non è di produzione.</span>
          <button className="btn" onClick={onClose} disabled={busy}>
            Chiudi
          </button>
          {!loading && !st?.active && (
            <button className="btn btn-danger" onClick={() => void enable()} disabled={!canEnable}>
              {busy ? <Loader2 className="size-4 animate-spin" /> : <Flame className="size-4" />} Attiva sudo senza password
            </button>
          )}
        </footer>
      </div>
    </div>
  );
}

/** Wherever the user is: the servers with passwordless sudo on, time left, «Revoca ora». */
export function BraveBar() {
  return (
    <>
      <BravePills />
      <ReportHost />
      <DialogHost />
    </>
  );
}

/** The Brave window opened with `openBrave`, outside the terminal: the server's own app path. */
function DialogHost() {
  const [conn, setConn] = useState<ConnectionConfig | null>(null);
  useEffect(() => {
    const on = (e: Event) => {
      const id = (e as CustomEvent<string>).detail;
      void api.listServers().then(
        (l) => {
          const s = l.find((x) => x.id === id);
          if (s?.ssh) setConn(serverConn(s));
        },
        (err) => notify(`Modalità brave: ${toAppError(err).message}`, "err"),
      );
    };
    window.addEventListener("connector:brave-open", on);
    return () => window.removeEventListener("connector:brave-open", on);
  }, []);
  return conn ? <BraveDialog key={conn.id} conn={conn} onClose={() => setConn(null)} /> : null;
}

function ReportHost() {
  const [serverId, setServerId] = useState<string | null>(null);
  useEffect(() => {
    const on = (e: Event) => setServerId((e as CustomEvent<string>).detail);
    window.addEventListener("connector:brave-report", on);
    return () => window.removeEventListener("connector:brave-report", on);
  }, []);
  return serverId ? <BraveReportDialog key={serverId} serverId={serverId} onClose={() => setServerId(null)} /> : null;
}

function BravePills() {
  const [list, setList] = useState<BraveStatus[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const warned = useRef(new Set<string>());
  const now = useNow();
  const [saved] = useState(loadBar);
  const [pos, setPos] = useState(saved.pos);
  const [collapsed, setCollapsed] = useState(saved.collapsed);
  // Not moved by hand and a web page in the bottom-right corner: bottom left, where it can be seen.
  const place = useFloatSide(320, 200, 200);
  const box = useRef<HTMLDivElement>(null);
  const moved = useRef(false);
  const brave = useBrave();
  // A flame that lights up (activation, extension) and pills that go out before leaving.
  const [fresh, setFresh] = useState<Record<string, number>>({});
  const [leaving, setLeaving] = useState<BraveStatus[]>([]);
  const toggle = (c: boolean) => {
    setCollapsed(c);
    saveBar({ pos, collapsed: c });
  };
  // Dragged anywhere but on its buttons; kept inside the window and remembered.
  const startDrag = (e: React.PointerEvent) => {
    const el = box.current;
    if (!el || e.button !== 0 || (e.target as HTMLElement).closest("button:not([role=status])")) return;
    const r = el.getBoundingClientRect();
    const dx = e.clientX - r.left, dy = e.clientY - r.top, x0 = e.clientX, y0 = e.clientY;
    moved.current = false;
    let last = pos;
    const move = (m: PointerEvent) => {
      if (!moved.current && Math.abs(m.clientX - x0) + Math.abs(m.clientY - y0) < 4) return;
      moved.current = true;
      last = { x: Math.max(0, Math.min(window.innerWidth - r.width, m.clientX - dx)), y: Math.max(0, Math.min(window.innerHeight - r.height, m.clientY - dy)) };
      setPos(last);
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      if (moved.current) saveBar({ pos: last, collapsed });
      window.setTimeout(() => (moved.current = false));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  useEffect(() => {
    void braveApi.list().then(setList, () => {});
    const un = listen<AgentEvent>("agent-event", ({ payload: ev }) => {
      if (ev.type !== "brave") return;
      const s = ev.status;
      setList((l) => {
        const before = l.find((x) => x.serverId === s.serverId);
        if (s.active && before?.until !== s.until) {
          const n = Date.now();
          setFresh((f) => ({ ...f, [s.serverId]: n }));
          window.setTimeout(() => setFresh((f) => (f[s.serverId] === n ? Object.fromEntries(Object.entries(f).filter(([k]) => k !== s.serverId)) : f)), 700);
        }
        if (!s.active && before) {
          setLeaving((x) => [...x.filter((y) => y.serverId !== s.serverId), before]);
          window.setTimeout(() => setLeaving((x) => x.filter((y) => y !== before)), 450);
        }
        return s.active ? [...l.filter((x) => x.serverId !== s.serverId), s] : l.filter((x) => x.serverId !== s.serverId);
      });
      if (!s.active) void monitorApi.notifyEventIfBackground("sudo senza password terminato", `${s.serverName ?? "Server"}: la regola non è più attiva`);
    });
    return () => void un.then((f) => f());
  }, []);
  const live = list.filter((s) => s.until && Date.parse(s.until) > now);
  useEffect(() => {
    for (const s of live) {
      const key = `${s.serverId}:${s.until}`;
      if (s.until && Date.parse(s.until) - now < 5 * 60_000 && !warned.current.has(key)) {
        warned.current.add(key);
        void monitorApi.notifyEventIfBackground("sudo senza password: mancano 5 minuti", `${s.serverName ?? "Server"}: scade alle ${hm(s.until)}`);
      }
    }
  }, [live, now]);
  const colleagues = Object.values(brave.team).filter((n) => Date.parse(n.until) > now && !live.some((s) => s.serverId === n.serverId));
  if (!live.length && !leaving.length && !colleagues.length) return null;
  const extend = async (s: BraveStatus) => {
    setBusy(s.serverId);
    try {
      await extendGrant(s, 15);
    } catch (e) {
      void confirmDialog({ title: "Prolunga non riuscita", body: toAppError(e).message, confirmLabel: "OK" });
    } finally {
      setBusy(null);
    }
  };
  const revoke = async (id: string) => {
    if (!(await confirmDialog({ title: "Revocare sudo senza password?", body: "La regola viene tolta subito dal server.", confirmLabel: "Revoca ora", danger: true }))) return;
    setBusy(id);
    try {
      await braveApi.disable(id);
      void offerReport(id);
    } catch (e) {
      void confirmDialog({ title: "Revoca non riuscita", body: toAppError(e).message, confirmLabel: "OK" });
    } finally {
      setBusy(null);
    }
  };
  const pulse = (s: BraveStatus) => (s.until && Date.parse(s.until) - now < 5 * 60_000 ? "animate-pulse" : "");
  const soonest = [...live].sort((a, b) => Date.parse(a.until!) - Date.parse(b.until!))[0];
  const teamSoonest = [...colleagues].sort((a, b) => Date.parse(a.until) - Date.parse(b.until))[0];
  // Reduced: one bubble for your grants, one for the colleagues', side by side; a click opens both.
  const shrink = (
    <button className="shrink-0 rounded-full p-0.5 hover:bg-white/20" onClick={() => toggle(true)} title="Riduci (resta visibile il tempo che manca)">
      <Minimize2 className="size-3.5" />
    </button>
  );
  return (
    <div
      ref={box}
      data-overlay-ignore={place.side === "over" && !pos ? undefined : ""}
      data-brave-pills
      className="fixed z-40 flex cursor-grab touch-none select-none flex-col items-end gap-1 active:cursor-grabbing"
      style={pos ? { left: pos.x, top: pos.y } : place.side === "left" ? { left: 16, bottom: 40 } : { right: 16, bottom: 40 }}
      onPointerDown={startDrag}
      title="Trascina per spostare"
    >
      {collapsed ? (
        <div className="flex items-center gap-1.5">
          {teamSoonest && (
            <button
              role="status"
              className="anim-pop flex items-center gap-1.5 rounded-full border border-red-500 bg-white py-0.5 pr-2.5 pl-0.5 text-xs font-semibold text-red-700 shadow-lg dark:bg-zinc-900 dark:text-red-400"
              onClick={() => !moved.current && toggle(false)}
              title={`sudo senza password (modalità brave) acceso da colleghi: ${colleagues.map((n) => `${n.serverName} (${n.by}, fino alle ${hm(n.until)})`).join(", ")}. Clic per espandere, trascina per spostare`}
            >
              <Ring s={teamSoonest} now={now} team>
                <Flame className="brave-flicker size-3" />
              </Ring>
              <span className="tabular-nums">{colleagues.length > 1 ? `${colleagues.length} colleghi · ${left(teamSoonest.until, now)}` : `${teamSoonest.by} · ${left(teamSoonest.until, now)}`}</span>
            </button>
          )}
          {soonest && (
            <button
              role="status"
              className={`anim-pop flex items-center gap-1.5 rounded-full bg-red-600 py-0.5 pr-2.5 pl-0.5 text-xs font-semibold text-white shadow-lg ${live.some((s) => pulse(s)) ? "animate-pulse" : ""}`}
              onClick={() => !moved.current && toggle(false)}
              title={`sudo senza password (modalità brave) su ${live.map((s) => s.serverName ?? s.serverId).join(", ")}: clic per espandere, trascina per spostare`}
            >
              <Ring s={soonest} now={now}>
                <Flame className={`size-3 ${fresh[soonest.serverId] ? "brave-ignite" : "brave-flicker"}`} />
              </Ring>
              <span className="tabular-nums">{live.length > 1 ? `${live.length} server · ${left(soonest.until!, now)}` : left(soonest.until!, now)}</span>
            </button>
          )}
        </div>
      ) : (
        live.map((s, i) => (
          <div key={s.serverId} role="status" className={`anim-pop flex max-w-[80vw] items-center gap-2 rounded-full bg-red-600 py-0.5 pr-3 pl-1 text-xs text-white shadow-lg ${pulse(s)}`}>
            <GripVertical className="size-3.5 shrink-0 opacity-70" />
            <Ring s={s} now={now}>
              <Flame className={`size-3 ${fresh[s.serverId] ? "brave-ignite" : "brave-flicker"}`} />
            </Ring>
            <span className="min-w-0 truncate">
              sudo senza password (modalità brave{s.scope === "services" ? ", solo servizi" : ""}) su <b>{s.serverName ?? s.serverId}</b> · ancora <span className="tabular-nums">{s.until ? left(s.until, now) : "?"}</span>
            </span>
            <button className="shrink-0 rounded-full bg-white/10 px-2 py-0.5 hover:bg-white/30" onClick={() => void extend(s)} disabled={busy === s.serverId} title={`Prolunga di 15 minuti (${scopeText(s)})`}>
              +15
            </button>
            <button className="shrink-0 rounded-full bg-white/20 px-2 py-0.5 font-semibold hover:bg-white/30" onClick={() => void revoke(s.serverId)} disabled={busy === s.serverId}>
              {busy === s.serverId ? <Loader2 className="size-3 animate-spin" /> : "Revoca ora"}
            </button>
            {i === 0 && shrink}
          </div>
        ))
      )}
      {leaving.map((s) => (
        <div key={`out:${s.serverId}`} className="brave-out flex items-center gap-2 rounded-full bg-zinc-600 px-3 py-1 text-xs text-white shadow-lg">
          <Flame className="size-3.5" /> sudo senza password (modalità brave) spento su <b>{s.serverName ?? s.serverId}</b>
        </div>
      ))}
      {!collapsed &&
        colleagues.map((n, i) => (
          <div key={`team:${n.serverId}`} role="status" className="anim-pop flex max-w-[80vw] items-center gap-2 rounded-full border border-red-500 bg-white/95 px-3 py-1 text-xs text-red-700 shadow-lg dark:bg-zinc-900/95 dark:text-red-400" title={n.reason ? `Motivo: ${n.reason}` : undefined}>
            <Flame className="brave-flicker size-3.5 shrink-0" />
            <span className="min-w-0 truncate">
              <b>{n.serverName}</b>: sudo senza password (modalità brave{n.scope === "services" ? ", solo servizi" : ""}) acceso da {n.by} fino alle {hm(n.until)}
            </span>
            <button className="shrink-0 rounded-full bg-red-600/10 px-2 py-0.5 font-semibold hover:bg-red-600/20" onClick={() => navigate({ type: "terminal", connId: n.serverId })} title="Apri il Terminale del server: da lì si vede la regola e la si può revocare">
              Apri
            </button>
            {i === 0 && !live.length && <span className="contents [&>button:hover]:bg-red-600/15">{shrink}</span>}
          </div>
        ))}
    </div>
  );
}

/** The time left as a ring that empties: white, amber in the last 10 minutes, yellow in the last 5. */
function Ring({ s, now, team, children }: { s: { since: string | null; until: string | null }; now: number; team?: boolean; children: React.ReactNode }) {
  const end = s.until ? Date.parse(s.until) : now;
  const total = s.since ? end - Date.parse(s.since) : 0;
  const rest = Math.max(0, end - now);
  const f = total > 0 ? Math.min(1, rest / total) : 1;
  const r = 9;
  const c = 2 * Math.PI * r;
  // On the white bubble of a colleague's grant: red, amber in the last 10 minutes.
  const color = team ? (rest < 10 * 60_000 ? "#f59e0b" : "#dc2626") : rest < 5 * 60_000 ? "#fef08a" : rest < 10 * 60_000 ? "#fbbf24" : "#ffffff";
  return (
    <span className="relative flex size-6 shrink-0 items-center justify-center">
      <svg viewBox="0 0 24 24" className="absolute inset-0 size-6 -rotate-90" aria-hidden>
        <circle cx="12" cy="12" r={r} fill="none" stroke={team ? "rgb(220 38 38 / 0.18)" : "rgb(255 255 255 / 0.25)"} strokeWidth="2.5" />
        <circle cx="12" cy="12" r={r} fill="none" stroke={color} strokeWidth="2.5" strokeLinecap="round" strokeDasharray={c} strokeDashoffset={c * (1 - f)} style={{ transition: "stroke-dashoffset 1s linear, stroke 0.4s" }} />
      </svg>
      {children}
    </span>
  );
}
