/**
 * A change proposed by an agent (MCP propose_sql / propose_redis): the reason, the statements
 * (editable SQL), the rows they touch now, and Approva / Rifiuta. Shown wherever the user is;
 * nothing is written before the approval.
 */
import { Bot, Cable, Check, Database, FileCode2, Fingerprint, KeyRound, LayoutDashboard, MessageSquare, ShieldAlert, Sparkles, X } from "lucide-react";
import { SecretInput } from "../../lib/SecretInput";
import type { ReactNode } from "react";
import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AGENT_NAMES, agentApi, toAppError, type AgentEvent, type AgentProposal, type ProposalItem } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { dangerous } from "../../lib/dangerous";
import { monitorApi } from "../../lib/monitor";
import { notify } from "../../lib/notify";
import { lazyView } from "../../lib/lazy";
import { invoke } from "@tauri-apps/api/core";
import { formDialog } from "../../lib/dialog";

// CodeMirror and the merge view load when a file proposal is shown, not with the app.
const FileDiff = lazyView(() => import("./FileDiff").then((m) => m.FileDiff));

const NAMES = AGENT_NAMES;
/** The Assistente («L'Assistente») or an agent (OpenCode…), with the right article: «dall'Assistente» / «da OpenCode», «all'Assistente» / «a OpenCode», «l'Assistente» / «OpenCode». */
const isAssistant = (name: string) => name.startsWith("L'");
const daName = (name: string) => (isAssistant(name) ? `dall'${name.slice(2)}` : `da ${name}`);
const aName = (name: string) => (isAssistant(name) ? `all'${name.slice(2)}` : `a ${name}`);
const lowName = (name: string) => (isAssistant(name) ? `l'${name.slice(2)}` : name);
const WAIT_MS = 10 * 60_000;

export function ProposalHost() {
  const [queue, setQueue] = useState<AgentProposal[]>([]);
  useEffect(() => {
    void agentApi.pending().then(setQueue, () => {});
    const un = listen<AgentEvent>("agent-event", ({ payload: ev }) => {
      if (ev.type === "proposal") {
        setQueue((q) => (q.some((p) => p.id === ev.proposal.id) ? q : [...q, ev.proposal]));
        const p = ev.proposal;
        void monitorApi.notifyEventIfBackground(`${NAMES[p.agent] ?? p.agent} ${p.kind === "access" ? "chiede di usare un server" : p.kind === "mcp" ? `chiede di usare ${p.resource}` : p.kind === "shell" ? "chiede di eseguire un comando" : p.kind === "secret" ? "chiede di inserire un segreto" : p.kind === "confirm" ? "chiede una conferma" : p.kind === "prodguard" ? "vuole lanciare un comando verso la produzione" : p.kind === "serial" ? "vuole inviare sulla porta seriale" : p.kind === "nodered_action" ? noderedAction(p).title : p.kind === "tunnel" ? "propone nuovi tunnel" : p.kind === "resource" ? "propone una nuova risorsa" : "chiede una modifica"}`, `${p.serverName} / ${p.kind === "file" || p.kind === "shell" || p.kind === "prodguard" || p.kind === "serial" ? p.items.map((i) => i.text).join(", ") : p.resource}: ${p.reason}`);
      } else if (ev.type === "proposalClosed") {
        setQueue((q) => q.filter((p) => p.id !== ev.id));
      } else if (ev.type === "applyFailed") {
        void monitorApi.notifyEventIfBackground(`Modifica approvata NON applicata`, `${ev.what}: ${ev.message}`);
      } else if (ev.type === "appliedFree") {
        notify(`${NAMES[ev.agent] ?? ev.agent} su ${ev.resource} (Node-RED di prova): ${ev.what}`, "info");
      }
    });
    return () => void un.then((f) => f());
  }, []);
  const p = queue[0];
  if (!p) return null;
  const done = () => setQueue((q) => q.filter((x) => x.id !== p.id));
  if (p.kind === "access") return <AccessDialog key={p.id} p={p} onDone={done} />;
  if (p.kind === "mcp") return <McpToolDialog key={p.id} p={p} onDone={done} />;
  if (p.kind === "secret") return <SecretDialog key={p.id} p={p} onDone={done} />;
  if (p.kind === "confirm") return <ConfirmDialog key={p.id} p={p} onDone={done} />;
  if (p.kind === "prodguard") return <ProdGuardDialog key={p.id} p={p} onDone={done} />;
  if (p.kind === "serial") return <SerialSendDialog key={p.id} p={p} onDone={done} />;
  if (p.kind === "tunnel" || p.kind === "resource") return <SetupDialog key={p.id} p={p} onDone={done} />;
  return <ProposalDialog key={p.id} p={p} more={queue.length - 1} onDone={done} />;
}

/** A chat asks to use a tool of an MCP server set to «chiedi» (Servizi MCP → Strumenti → permessi). */
/**
 * «Rispondi…»: a question or a remark for the agent, neither approving nor rejecting. The agent is
 * waiting inside its request, so the request closes; it reads that it is not a refusal, answers
 * and proposes again if needed. Null when cancelled or empty.
 */
export async function askReply(name: string): Promise<string | null> {
  const v = await formDialog({
    title: `Rispondi ${aName(name)}`,
    body: `Una domanda o una precisazione, senza approvare né rifiutare. La richiesta si chiude e non parte niente: ${lowName(name)} legge che non è un rifiuto, ti risponde e, se serve, ripropone.`,
    fields: [{ name: "message", label: "Messaggio", multiline: true, placeholder: "Per esempio: perché ti serve? Usa invece…" }],
    confirmLabel: "Invia",
  });
  return v?.message.trim() || null;
}

/** The «Rispondi…» button of a dialog: sends the message as the decision. */
function ReplyButton({ p, busy, onDone, onError }: { p: AgentProposal; busy: boolean; onDone: () => void; onError: (m: string) => void }) {
  const send = async () => {
    const message = await askReply(NAMES[p.agent] ?? p.agent);
    if (!message) return;
    try {
      await agentApi.decide(p.id, { approve: false, sql: null, reason: null, files: null, command: null, autoMinutes: null, message });
      onDone();
    } catch (e) {
      onError(toAppError(e).message);
    }
  };
  return (
    <button type="button" className="btn" disabled={busy} onClick={() => void send()} title="Una domanda o una precisazione, senza approvare né rifiutare: risponde e, se serve, ripropone">
      <MessageSquare className="size-4" /> Rispondi…
    </button>
  );
}

function McpToolDialog({ p, onDone }: { p: AgentProposal; onDone: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [always, setAlways] = useState(false);
  const args = (p.items[0]?.before ?? {}) as Record<string, unknown>;
  const decide = async (approve: boolean) => {
    setBusy(true);
    try {
      await agentApi.decide(p.id, { approve, sql: null, reason: null, files: null, command: null, autoMinutes: null, always: approve && always });
      onDone();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };
  const entries = Object.entries(args);
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div role="dialog" aria-label="Conferma di uno strumento MCP" className="anim-pop flex max-h-[85vh] w-[560px] max-w-[calc(100vw-32px)] flex-col rounded-lg border border-zinc-200 bg-white shadow-xl dark:border-zinc-800 dark:bg-zinc-900">
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <Sparkles className="size-5 shrink-0 text-violet-600" />
          <div className="min-w-0 flex-1 font-semibold">
            La chat vuole usare «{p.resource}» di «{p.serverName}»
          </div>
        </header>
        <div className="min-h-0 flex-1 space-y-3 overflow-auto px-5 py-4 text-sm">
          {entries.length ? (
            <table className="w-full text-xs">
              <tbody>
                {entries.map(([k, v]) => (
                  <tr key={k} className="border-b border-zinc-100 align-top dark:border-zinc-800">
                    <td className="py-1 pr-3 font-medium whitespace-nowrap text-zinc-500">{k}</td>
                    <td className="py-1 break-all whitespace-pre-wrap select-text">{typeof v === "string" ? v : JSON.stringify(v, null, 2)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          ) : (
            <p className="text-xs text-zinc-500">Senza parametri.</p>
          )}
          <label className="flex items-center gap-2 text-xs">
            <input type="checkbox" checked={always} onChange={(e) => setAlways(e.target.checked)} />
            Da ora consenti sempre questo strumento (si cambia in Servizi MCP → Strumenti)
          </label>
          {error && <p className="text-xs text-red-600">{error}</p>}
        </div>
        <footer className="flex justify-end gap-2 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <button className="btn" disabled={busy} onClick={() => void decide(false)}>
            <X className="size-4" /> Rifiuta
          </button>
          <ReplyButton p={p} busy={busy} onDone={onDone} onError={setError} />
          <button className="btn btn-primary" disabled={busy} onClick={() => void decide(true)}>
            <Check className="size-4" /> Consenti
          </button>
        </footer>
      </div>
    </div>
  );
}

/**
 * The chat needs a secret (token, API key, password) of an environment of the personal API
 * collection: the user types it here, with the host it may be sent to. The value goes straight
 * to the vault (`api_env_secret_bind`); the chat only learns that it was set.
 */
function SecretDialog({ p, onDone }: { p: AgentProposal; onDone: () => void }) {
  const key = p.items[0]?.text ?? "";
  const before = (p.items[0]?.before ?? null) as { host?: string; oauth?: { authUrl: string; tokenUrl: string; clientId: string; grant: string } } | null;
  const oauth = before?.oauth;
  const [host, setHost] = useState(String(before?.host ?? ""));
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const decide = async (approve: boolean) => {
    setBusy(true);
    setError(null);
    try {
      if (approve && oauth) await invoke("api_oauth_connect", { envId: p.resourceId, clientSecret: value.trim() || null, host });
      else if (approve) await invoke("api_env_secret_bind", { envId: p.resourceId, key, host, value });
      await agentApi.decide(p.id, { approve, sql: null, reason: null, files: null, command: null, autoMinutes: null });
      onDone();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };
  const shownHost = host.trim().replace(/^https?:\/\//, "").split(/[/:]/)[0];
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div role="dialog" aria-label="Inserisci un segreto" className="anim-pop w-[520px] max-w-[calc(100vw-32px)] rounded-lg border border-zinc-200 bg-white shadow-xl dark:border-zinc-800 dark:bg-zinc-900">
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <KeyRound className="size-5 shrink-0 text-violet-600" />
          <div className="min-w-0 flex-1 font-semibold">
            {oauth ? `L'Assistente chiede di collegare «${p.resource}» con OAuth` : <>L'Assistente ha bisogno di {"{{"}{key}{"}}"} per «{p.resource}»</>}
          </div>
        </header>
        <form
          className="space-y-3 px-5 py-4 text-sm"
          onSubmit={(e) => {
            e.preventDefault();
            void decide(true);
          }}
        >
          {p.reason && <blockquote className="border-l-4 border-violet-400 bg-violet-50 px-3 py-2 whitespace-pre-wrap select-text dark:bg-violet-950/30">{p.reason}</blockquote>}
          {oauth && (
            <table className="w-full text-xs">
              <tbody>
                {[
                  ["Accesso", oauth.grant === "client_credentials" ? "credenziali dell'app (senza browser)" : oauth.authUrl],
                  ["Token da", oauth.tokenUrl],
                  ["Client id", oauth.clientId],
                ].map(([k, v]) => (
                  <tr key={k} className="align-top">
                    <td className="py-0.5 pr-3 font-medium whitespace-nowrap text-zinc-500">{k}</td>
                    <td className="py-0.5 font-mono break-all select-text">{v}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <label className="block">
            <span className="mb-0.5 block text-xs font-medium">{oauth ? "Client secret (se il portale lo richiede; vuoto: tiene quello salvato)" : "Valore"}</span>
            <input className="field w-full font-mono" type="password" autoFocus autoComplete="off" value={value} onChange={(e) => setValue(e.target.value)} />
          </label>
          <label className="block">
            <span className="mb-0.5 block text-xs font-medium">{oauth ? "Il token si manda solo alle API di" : "Si può mandare solo a"}</span>
            <input className="field w-full font-mono" placeholder="api.esempio.it" value={host} onChange={(e) => setHost(e.target.value)} />
          </label>
          <p className="text-xs text-zinc-500">
            {oauth ? (oauth.grant === "client_credentials" ? "Collega chiede il token al portale. " : "Collega apre la pagina di accesso del portale nel browser; poi torna qui. ") : ""}
            Il valore va nella cassaforte di Skipper (Questo Mac → API → Ambienti): l'Assistente non lo vede, sa solo che c'è. Le richieste che lo usano partono solo verso <b>{shownHost || "l'indirizzo indicato"}</b>; verso qualsiasi altro indirizzo Skipper le blocca.
          </p>
          {error && <p className="text-xs text-red-600">{error}</p>}
          <footer className="flex justify-end gap-2 pt-1">
            <button type="button" className="btn" disabled={busy} onClick={() => void decide(false)}>
              <X className="size-4" /> Non ora
            </button>
            <button type="submit" className="btn btn-primary" disabled={busy || (!oauth && !value.trim()) || !shownHost}>
              <Check className="size-4" /> {oauth ? (busy ? "In attesa dell'accesso…" : "Collega") : "Salva"}
            </button>
          </footer>
        </form>
      </div>
    </div>
  );
}

/** Claude Code proposes new tunnels or a new resource of a server (mcp/setup.rs): nothing is saved
 * before «Aggiungi»; the resource's password, if any, is typed here and never reaches Claude Code. */
function SetupDialog({ p, onDone }: { p: AgentProposal; onDone: () => void }) {
  const tunnels = p.kind === "tunnel";
  const r = (p.items[0]?.before ?? {}) as { kindLabel?: string; host?: string; port?: number; username?: string; database?: string | null; readOnly?: boolean; notes?: string; shared?: boolean };
  const [secret, setSecret] = useState("");
  const [why, setWhy] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const name = NAMES[p.agent] ?? p.agent;
  const decide = async (approve: boolean) => {
    setBusy(true);
    setError(null);
    try {
      await agentApi.decide(p.id, { approve, sql: null, reason: approve ? null : why.trim() || null, files: null, command: null, autoMinutes: null, secret: approve && !tunnels && secret ? secret : null });
      onDone();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };
  const rows: [string, string][] = tunnels
    ? []
    : ([
        ["Tipo", r.kindLabel ?? ""],
        ["Indirizzo (visto dal server)", `${r.host ?? ""}:${r.port ?? ""}`],
        ["Utente", r.username ?? ""],
        ["Database", r.database ?? ""],
        ["Sola lettura", r.readOnly ? "sì" : ""],
        ["Note", r.notes ?? ""],
      ] as [string, string][]).filter(([, v]) => v);
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div role="dialog" aria-label={tunnels ? "Nuovi tunnel" : "Nuova risorsa"} className="anim-pop w-[560px] max-w-[calc(100vw-32px)] rounded-lg border border-zinc-200 bg-white shadow-xl dark:border-zinc-800 dark:bg-zinc-900">
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          {tunnels ? <Cable className="size-5 shrink-0 text-violet-600" /> : <Database className="size-5 shrink-0 text-violet-600" />}
          <div className="min-w-0 flex-1">
            <div className="font-semibold">{tunnels ? `${name} propone ${p.items.length === 1 ? "un nuovo tunnel" : `${p.items.length} nuovi tunnel`}` : `${name} propone una nuova risorsa: «${p.resource}»`}</div>
            <div className="truncate text-xs text-zinc-500">
              sul server {p.serverName}
              {p.production ? " · produzione" : ""}
            </div>
          </div>
        </header>
        <form
          className="space-y-3 px-5 py-4 text-sm"
          onSubmit={(e) => {
            e.preventDefault();
            void decide(true);
          }}
        >
          {p.reason && <blockquote className="border-l-4 border-violet-400 bg-violet-50 px-3 py-2 whitespace-pre-wrap select-text dark:bg-violet-950/30">{p.reason}</blockquote>}
          {tunnels ? (
            <ul className="space-y-1 font-mono text-xs select-text">
              {p.items.map((it, i) => (
                <li key={i} className="rounded bg-zinc-100 px-2 py-1 dark:bg-zinc-800">
                  {it.text}
                </li>
              ))}
            </ul>
          ) : (
            <table className="w-full text-xs">
              <tbody>
                {rows.map(([k, v]) => (
                  <tr key={k} className="align-top">
                    <td className="py-0.5 pr-3 font-medium whitespace-nowrap text-zinc-500">{k}</td>
                    <td className="py-0.5 font-mono break-all select-text">{v}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {!tunnels && (
            <label className="block">
              <span className="mb-0.5 block text-xs font-medium">Password (facoltativa: si può aggiungere dopo con Modifica)</span>
              <SecretInput className="field w-full font-mono" autoComplete="off" value={secret} onChange={(e) => setSecret(e.target.value)} />
            </label>
          )}
          <p className="text-xs text-zinc-500">
            {tunnels ? "I tunnel restano spenti: li accendi tu dallo strumento Tunnel del server." : `La password va nella cassaforte di Skipper: ${lowName(name)} non la vede.`}
            {p.items.some((i) => (i.before as { shared?: boolean } | null)?.shared) ? " Il server è condiviso: la modifica arriva anche al team." : ""}
          </p>
          <input className="field w-full text-xs" placeholder={`Perché no (facoltativo, lo legge ${lowName(name)})`} value={why} onChange={(e) => setWhy(e.target.value)} />
          {error && <p className="text-xs text-red-600">{error}</p>}
          <footer className="flex justify-end gap-2 pt-1">
            <button type="button" className="btn" disabled={busy} onClick={() => void decide(false)}>
              <X className="size-4" /> Rifiuta
            </button>
            <ReplyButton p={p} busy={busy} onDone={onDone} onError={setError} />
            <button type="submit" className="btn btn-primary" disabled={busy}>
              <Check className="size-4" /> Aggiungi
            </button>
          </footer>
        </form>
      </div>
    </div>
  );
}

/** The chat asks to confirm something that cannot be undone (deleting a personal dashboard). */
function ConfirmDialog({ p, onDone }: { p: AgentProposal; onDone: () => void }) {
  // «Elimina» (a dashboard) or the label the chat's request asks for (e.g. «Consenti» a new address).
  const label = String((p.items[0]?.before as { confirm?: string } | null)?.confirm ?? "Elimina");
  const destructive = label === "Elimina";
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const decide = async (approve: boolean) => {
    setBusy(true);
    try {
      await agentApi.decide(p.id, { approve, sql: null, reason: null, files: null, command: null, autoMinutes: null });
      onDone();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div role="dialog" aria-label="Conferma" className="anim-pop w-[480px] max-w-[calc(100vw-32px)] rounded-lg border border-zinc-200 bg-white shadow-xl dark:border-zinc-800 dark:bg-zinc-900">
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <LayoutDashboard className="size-5 shrink-0 text-violet-600" />
          <div className="min-w-0 flex-1 font-semibold">{p.items[0]?.text ?? "Confermi?"}</div>
        </header>
        <div className="space-y-3 px-5 py-4 text-sm">
          {p.reason && <blockquote className="border-l-4 border-violet-400 bg-violet-50 px-3 py-2 whitespace-pre-wrap select-text dark:bg-violet-950/30">{p.reason}</blockquote>}
          <p className="text-xs text-zinc-500">{destructive ? "Lo chiede l'Assistente. Non si può annullare." : "Lo chiede l'Assistente. Le richieste partono solo verso gli indirizzi che consenti; quelli dei segreti che inserisci sono già consentiti."}</p>
          {error && <p className="text-xs text-red-600">{error}</p>}
        </div>
        <footer className="flex justify-end gap-2 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <button className="btn" disabled={busy} onClick={() => void decide(false)}>
            <X className="size-4" /> No
          </button>
          <button className={`btn ${destructive ? "btn-danger" : "btn-primary"}`} disabled={busy} onClick={() => void decide(true)}>
            <Check className="size-4" /> {label}
          </button>
        </footer>
      </div>
    </div>
  );
}

/** Claude Code on the Mac is about to run a Bash command that reaches a production server
 *  (ssh, scp, rsync, sftp): it waits for this answer (mcp/prodguard.rs, plugin hook PreToolUse). */
function ProdGuardDialog({ p, onDone }: { p: AgentProposal; onDone: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [why, setWhy] = useState("");
  const decide = async (approve: boolean) => {
    setBusy(true);
    try {
      await agentApi.decide(p.id, { approve, sql: null, reason: approve ? null : why.trim() || null, files: null, command: null, autoMinutes: null });
      onDone();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div role="dialog" aria-label="Comando verso la produzione" className="anim-pop w-[600px] max-w-[calc(100vw-32px)] rounded-lg border border-red-500 bg-white shadow-xl dark:bg-zinc-900">
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <ShieldAlert className="size-5 shrink-0 text-red-600" />
          <div className="min-w-0 flex-1 font-semibold">
            Claude Code vuole lanciare un comando su «{p.serverName}» <span className="ml-1 rounded bg-red-600 px-1 text-[10px] font-bold text-white">PROD</span>
          </div>
        </header>
        <div className="space-y-3 px-5 py-4 text-sm">
          <pre className="max-h-64 overflow-auto rounded border border-zinc-200 bg-zinc-50 p-2 font-mono text-xs whitespace-pre-wrap select-text dark:border-zinc-700 dark:bg-zinc-950">{p.items[0]?.text}</pre>
          {p.schema && <p className="text-xs text-zinc-500">Dalla sessione di Claude Code in {p.schema}</p>}
          <input className="field text-xs" placeholder="Perché no (facoltativo, lo legge Claude Code)" value={why} onChange={(e) => setWhy(e.target.value)} onKeyDown={(e) => e.key === "Enter" && !busy && void decide(false)} />
          <p className="text-xs text-zinc-500">Il comando parte dal Mac solo se lo consenti; in ogni caso finisce nel registro produzione. Se non rispondi, dopo 9 minuti Claude Code lo chiede nel suo terminale.</p>
          {error && <p className="text-xs text-red-600">{error}</p>}
        </div>
        <footer className="flex justify-end gap-2 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <button className="btn" disabled={busy} onClick={() => void decide(false)}>
            <X className="size-4" /> Rifiuta
          </button>
          <ReplyButton p={p} busy={busy} onDone={onDone} onError={setError} />
          <button className="btn btn-danger" disabled={busy} onClick={() => void decide(true)}>
            <Check className="size-4" /> Consenti
          </button>
        </footer>
      </div>
    </div>
  );
}

/** Claude Code proposes bytes for a serial port open in «Questo Mac → Seriale» (mcp/serial_tools.rs):
 *  the text with its control characters visible, the exact bytes in hex, the reason. */
function SerialSendDialog({ p, onDone }: { p: AgentProposal; onDone: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [why, setWhy] = useState("");
  const it = p.items[0];
  const decide = async (approve: boolean) => {
    setBusy(true);
    try {
      await agentApi.decide(p.id, { approve, sql: null, reason: approve ? null : why.trim() || null, files: null, command: null, autoMinutes: null });
      onDone();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div role="dialog" aria-label="Invio sulla porta seriale" className="anim-pop w-[600px] max-w-[calc(100vw-32px)] rounded-lg border border-zinc-200 bg-white shadow-xl dark:border-zinc-700 dark:bg-zinc-900">
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <Cable className="size-5 shrink-0 text-sky-600" />
          <div className="min-w-0 flex-1">
            <div className="font-semibold">{NAMES[p.agent] ?? p.agent} vuole inviare sulla porta seriale</div>
            <div className="truncate text-xs text-zinc-500">{p.resource}</div>
          </div>
        </header>
        <div className="space-y-3 px-5 py-4 text-sm">
          {p.reason && <p className="whitespace-pre-wrap">{p.reason}</p>}
          <div>
            <div className="mb-1 text-xs text-zinc-500">Testo (␍ è Invio, CR; ␊ è a capo, LF)</div>
            <pre className="max-h-40 overflow-auto rounded border border-zinc-200 bg-zinc-50 p-2 font-mono text-xs whitespace-pre-wrap select-text dark:border-zinc-700 dark:bg-zinc-950">{it?.text}</pre>
          </div>
          <div>
            <div className="mb-1 text-xs text-zinc-500">Byte esatti in esadecimale ({it?.count ?? 0})</div>
            <pre className="max-h-32 overflow-auto rounded border border-zinc-200 bg-zinc-50 p-2 font-mono text-xs whitespace-pre-wrap select-text dark:border-zinc-700 dark:bg-zinc-950">{it?.note}</pre>
          </div>
          <input className="field text-xs" placeholder="Perché no (facoltativo, lo legge Claude Code)" value={why} onChange={(e) => setWhy(e.target.value)} onKeyDown={(e) => e.key === "Enter" && !busy && void decide(false)} />
          <p className="text-xs text-zinc-500">Parte solo se lo approvi; quello che il dispositivo risponde torna a Claude Code.</p>
          {error && <p className="text-xs text-red-600">{error}</p>}
        </div>
        <footer className="flex justify-end gap-2 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <button className="btn" disabled={busy} onClick={() => void decide(false)}>
            <X className="size-4" /> Rifiuta
          </button>
          <ReplyButton p={p} busy={busy} onDone={onDone} onError={setError} />
          <button className="btn btn-primary" disabled={busy} onClick={() => void decide(true)}>
            <Check className="size-4" /> Invia
          </button>
        </footer>
      </div>
    </div>
  );
}

/** The Assistente's chat asks to use a server whose «Accesso degli agenti» is off, for this chat only. */
function AccessDialog({ p, onDone }: { p: AgentProposal; onDone: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const decide = async (approve: boolean) => {
    setBusy(true);
    try {
      await agentApi.decide(p.id, { approve, sql: null, reason: null, files: null, command: null, autoMinutes: null });
      onDone();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div role="dialog" aria-label="Accesso a un server" className={`anim-pop w-[560px] max-w-[calc(100vw-32px)] rounded-lg border bg-white shadow-xl dark:bg-zinc-900 ${p.production ? "border-red-500" : "border-zinc-200 dark:border-zinc-800"}`}>
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <Sparkles className="size-5 shrink-0 text-violet-600" />
          <div className="min-w-0 flex-1 font-semibold">L'Assistente chiede di usare «{p.serverName}»</div>
          {p.production && <span className="rounded bg-red-600 px-1.5 text-[11px] font-bold text-white">PRODUZIONE</span>}
        </header>
        <div className="space-y-3 px-5 py-4 text-sm">
          <blockquote className="border-l-4 border-violet-400 bg-violet-50 px-3 py-2 whitespace-pre-wrap select-text dark:bg-violet-950/30">{p.reason}</blockquote>
          <p className="text-zinc-600 dark:text-zinc-300">
            Su questo server l'accesso degli agenti è spento. Se lo consenti, <b>solo in questa chat</b> l'Assistente potrà leggere database, Redis, log e stato del server, e proporre modifiche e comandi, ognuno da approvare. L'impostazione del server non cambia; l'accesso finisce con «Nuova chat», con la ✕ sul nome del server nella chat o alla chiusura di Skipper.
          </p>
          {error && <p className="text-xs text-red-600">{error}</p>}
        </div>
        <footer className="flex justify-end gap-2 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <button className="btn" disabled={busy} onClick={() => void decide(false)}>
            <X className="size-4" /> No
          </button>
          <ReplyButton p={p} busy={busy} onDone={onDone} onError={setError} />
          <button className={`btn ${p.production ? "btn-danger" : "btn-primary"}`} disabled={busy} onClick={() => void decide(true)}>
            <Check className="size-4" /> Consenti per questa chat
          </button>
        </footer>
      </div>
    </div>
  );
}

function ProposalDialog({ p, more, onDone }: { p: AgentProposal; more: number; onDone: () => void }) {
  const original = useMemo(() => p.items.map((i) => i.text).join(";\n") + (p.kind === "sql" ? ";" : ""), [p]);
  const [sql, setSql] = useState(original);
  // Files: the proposed text of each, as the user leaves it.
  const proposed = useMemo(() => Object.fromEntries(p.items.map((i) => [i.text, String(i.before?.new ?? "")])), [p]);
  const [texts, setTexts] = useState<Record<string, string>>(proposed);
  // Shell: the command as the user leaves it, and the «approve the next ones» window.
  const shellOriginal = p.kind === "shell" ? (p.items[0]?.text ?? "") : "";
  const [command, setCommand] = useState(shellOriginal);
  const [autoMinutes, setAutoMinutes] = useState(0);
  const strict = p.kind === "shell" && !!p.items[0]?.before?.strict;
  const sudoOn = p.kind === "shell" && !!p.items[0]?.before?.sudo;
  const touchId = p.kind === "shell" && !!p.items[0]?.before?.touchId;
  const shellClass = p.kind === "shell" ? String(p.items[0]?.before?.class ?? (strict ? "warn" : "ask")) : "";
  const maxAuto = Number(p.items[0]?.before?.maxAuto ?? 30);
  /** Why this command stays out of the «approva automaticamente» window (shell, interpreter, root…). */
  const noAuto = p.kind === "shell" && p.items[0]?.before?.noAuto ? String(p.items[0].before.noAuto) : null;
  const editedFiles = p.kind === "file" ? p.items.filter((i) => texts[i.text] !== proposed[i.text]).map((i) => i.text) : [];
  /** The row of the footer: «Rifiuta…» (a reason) or «Rispondi…» (a message, not a rejection). */
  const [mode, setMode] = useState<null | "reject" | "reply">(null);
  const [why, setWhy] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [left, setLeft] = useState(() => Date.parse(p.created) + WAIT_MS - Date.now());
  useEffect(() => {
    const t = setInterval(() => setLeft(Date.parse(p.created) + WAIT_MS - Date.now()), 1000);
    return () => clearInterval(t);
  }, [p.created]);
  const edited = (p.kind === "sql" && sql.trim() !== original.trim()) || editedFiles.length > 0 || (p.kind === "shell" && command.trim() !== shellOriginal.trim());
  const risk = p.kind === "sql" && p.dbKind ? dangerous(sql, p.dbKind) : null;
  const name = NAMES[p.agent] ?? p.agent;

  const decide = async (approve: boolean) => {
    setBusy(true);
    setError(null);
    try {
      await agentApi.decide(p.id, {
        approve,
        sql: approve && edited && p.kind === "sql" ? sql : null,
        reason: approve || mode === "reply" ? null : why.trim() || null,
        message: !approve && mode === "reply" ? why.trim() : null,
        files: approve && editedFiles.length ? editedFiles.map((path) => ({ path, content: texts[path] })) : null,
        command: approve && p.kind === "shell" && edited ? command : null,
        autoMinutes: approve && p.kind === "shell" && !strict && autoMinutes > 0 ? autoMinutes : null,
      });
      onDone();
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };

  const mm = Math.max(0, Math.floor(left / 60_000));
  const ss = Math.max(0, Math.floor((left % 60_000) / 1000));
  return (
    <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div role="dialog" aria-label={`Modifica proposta ${daName(name)}`} className={`anim-pop flex max-h-[92vh] w-[880px] max-w-[calc(100vw-32px)] flex-col rounded-lg border bg-white shadow-xl dark:bg-zinc-900 ${p.production ? "border-red-500" : "border-zinc-200 dark:border-zinc-800"}`}>
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          {isAssistant(name) ? <Sparkles className="size-5 shrink-0 text-violet-600" /> : <Bot className="size-5 shrink-0 text-violet-600" />}
          <div className="min-w-0 flex-1">
            <div className="font-semibold">
              {p.kind === "shell" ? `${name} chiede di eseguire un comando sul server` : p.kind === "file" ? `${name} propone di modificare ${p.items.length === 1 ? "un file" : `${p.items.length} file`}` : p.kind === "api" ? `${name} propone una chiamata API` : p.kind === "nodered" ? `${name} propone di modificare i flussi Node-RED` : p.kind === "nodered_action" ? `${name} ${noderedAction(p).title}` : `${name} propone una modifica ${p.kind === "sql" ? "SQL" : "Redis"}`}
              {more > 0 && <span className="ml-2 text-xs font-normal text-zinc-500">e altre {more} in attesa</span>}
            </div>
            <div className="truncate text-xs text-zinc-500">
              {p.serverName} / {p.kind === "file" ? (p.schema ?? p.resource) : p.kind === "shell" ? `${p.resource}${p.schema ? ` · in ${p.schema}` : ""}` : p.resource}
              {p.kind === "sql" && p.schema ? ` · ${p.schema}` : ""}
              {p.kind === "redis" ? ` · db ${p.db ?? 0}` : ""}
              {p.kind === "api" && p.schema ? ` · ambiente ${p.schema}` : ""}
            </div>
          </div>
          {sudoOn && <span className="rounded bg-red-600 px-1.5 text-[11px] font-bold text-white" title="Sudo senza password è attivo: il comando può girare come root">SUDO ATTIVO</span>}
          {p.production && <span className="rounded bg-red-600 px-1.5 text-[11px] font-bold text-white">PRODUZIONE</span>}
          <span className={`text-xs tabular-nums ${left < 60_000 ? "text-red-600" : "text-zinc-500"}`} title={`Poi ${lowName(name)} riceve «nessuna risposta» e non viene applicato nulla`}>
            {mm}:{String(ss).padStart(2, "0")}
          </span>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4 text-sm">
          <p className="mb-1 text-xs font-semibold text-zinc-500 uppercase">Perché</p>
          <blockquote className="mb-4 border-l-4 border-violet-400 bg-violet-50 px-3 py-2 whitespace-pre-wrap select-text dark:bg-violet-950/30">{p.reason}</blockquote>

          {p.kind === "sql" ? (
            <>
              <p className="mb-1 flex items-center gap-2 text-xs font-semibold text-zinc-500 uppercase">
                SQL {edited && <span className="rounded bg-amber-500/20 px-1 text-[10px] text-amber-700 normal-case dark:text-amber-400">modificato da te</span>}
                {edited && (
                  <button className="text-[11px] font-normal text-sky-600 normal-case hover:underline" onClick={() => setSql(original)}>
                    ripristina
                  </button>
                )}
              </p>
              <textarea className="field mb-3 h-32 resize-y font-mono text-xs" value={sql} onChange={(e) => setSql(e.target.value)} spellCheck={false} />
              {risk && (
                <p className="mb-3 flex items-start gap-2 rounded border border-red-300 bg-red-50 px-3 py-2 text-xs text-red-800 dark:border-red-900 dark:bg-red-950/40 dark:text-red-300">
                  <ShieldAlert className="mt-0.5 size-4 shrink-0" /> Istruzione rischiosa: {risk}
                </p>
              )}
            </>
          ) : null}

          {p.kind === "shell" ? (
            <>
              <p className="mb-1 flex items-center gap-2 text-xs font-semibold text-zinc-500 uppercase">
                Comando {edited && <span className="rounded bg-amber-500/20 px-1 text-[10px] text-amber-700 normal-case dark:text-amber-400">modificato da te</span>}
                {edited && (
                  <button className="text-[11px] font-normal text-sky-600 normal-case hover:underline" onClick={() => setCommand(shellOriginal)}>
                    ripristina
                  </button>
                )}
              </p>
              <div className={`mb-1 rounded-t border border-b-0 px-3 py-2 font-mono text-xs break-all whitespace-pre-wrap select-text ${RISK[shellClass]?.box ?? RISK.ask.box}`}>
                <span className={`float-right ml-2 rounded px-1.5 py-0.5 font-sans text-[10px] font-bold uppercase ${RISK[shellClass]?.badge ?? RISK.ask.badge}`} title="Come Skipper classifica il comando proposto">
                  {RISK[shellClass]?.label ?? "Modifica"}
                </span>
                <ShellHighlight cmd={command} />
              </div>
              <textarea className="field mb-2 h-20 resize-y rounded-t-none font-mono text-xs" value={command} onChange={(e) => setCommand(e.target.value)} spellCheck={false} aria-label="Comando (modificabile)" />
              {edited && (
                <p className="mb-2 font-mono text-xs break-all text-zinc-500">
                  <span className="mr-1 font-sans">Proposto {daName(name)}:</span>
                  <s>{shellOriginal}</s>
                </p>
              )}
              {p.items[0]?.note && (
                <p className="mb-2 flex items-start gap-2 rounded border border-red-300 bg-red-50 px-3 py-2 text-xs text-red-800 dark:border-red-900 dark:bg-red-950/40 dark:text-red-300">
                  <ShieldAlert className="mt-0.5 size-4 shrink-0" /> {p.items[0].note}
                </p>
              )}
              {touchId && <p className="mb-2 text-xs text-red-700 dark:text-red-400">Comando pericoloso: dopo «Esegui» serve anche Touch ID (o la password del Mac).</p>}
              <p className="text-xs text-zinc-500">
                Gira con l'utente SSH del server, senza terminale interattivo, per al massimo {String(p.items[0]?.before?.timeout ?? 120)} secondi.
                {sudoOn ? " Sudo senza password è attivo: qualunque comando può diventare root (anche con «| sudo tee»)." : ""}
              </p>
              {noAuto && <p className="mt-2 text-xs text-amber-700 dark:text-amber-400">Non rientra nell'approvazione automatica: {noAuto}. Chiede ogni volta.</p>}
              {!strict && maxAuto > 0 && (
                <label className="mt-3 flex items-center gap-2 text-xs">
                  Approva anche i prossimi comandi di questa sessione per
                  <select className="field w-auto py-0.5 text-xs" value={autoMinutes} onChange={(e) => setAutoMinutes(Number(e.target.value))}>
                    <option value={0}>no, chiedi ogni volta</option>
                    {[5, 10, 15, 30, 60]
                      .filter((m) => m <= maxAuto)
                      .map((m) => (
                        <option key={m} value={m}>
                          {m} minuti
                        </option>
                      ))}
                  </select>
                  <span className="text-zinc-500">(chiedono comunque i comandi pericolosi, le redirezioni e le sostituzioni, le shell, gli interpreti, i comandi di rete e sudo)</span>
                </label>
              )}
            </>
          ) : p.kind === "file" ? (
            <>
              <p className="mb-1 text-xs font-semibold text-zinc-500 uppercase">Le modifiche, file per file</p>
              <p className="mb-2 text-xs text-zinc-500">In rosso le righe tolte, in verde quelle nuove. Puoi correggere il testo prima di approvare, o annullare un singolo blocco con «↶ Annulla modifica».</p>
              <div className="flex flex-col gap-3">
                {p.items.map((it) => (
                  <FileItem key={it.text} it={it} text={texts[it.text]} proposed={proposed[it.text]} onChange={(t) => setTexts((x) => ({ ...x, [it.text]: t }))} />
                ))}
              </div>
            </>
          ) : (
            <>
              <p className="mb-1 text-xs font-semibold text-zinc-500 uppercase">{p.kind === "sql" ? "Cosa tocca adesso" : p.kind === "api" ? "La richiesta" : p.kind === "nodered" ? "Le modifiche, flusso per flusso" : p.kind === "nodered_action" ? noderedAction(p).header : "Comandi e valori attuali"}</p>
              <div className="flex flex-col gap-3">
                {p.items.map((it, i) => (
                  <Item key={i} it={it} kind={p.kind} />
                ))}
              </div>
            </>
          )}
          {edited && p.kind === "sql" && <p className="mt-2 text-xs text-amber-700 dark:text-amber-400">L'anteprima si riferisce all'SQL proposto {daName(name)}: con le tue modifiche viene ricontrollato all'approvazione.</p>}
        </div>
        {error && <p className="mx-5 mb-2 rounded bg-red-50 px-3 py-2 text-xs whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
        <footer className="flex items-center gap-2 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
          {mode ? (
            <>
              <input
                className="field flex-1"
                autoFocus
                placeholder={mode === "reply" ? `Una domanda o una precisazione: ${p.kind === "shell" ? "il comando non parte" : "non si applica niente"}, ${lowName(name)} risponde e può riproporre…` : `Perché no (${lowName(name)} lo legge)…`}
                value={why}
                onChange={(e) => setWhy(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && !busy && (mode === "reject" || why.trim()) && void decide(false)}
              />
              <button className="btn" onClick={() => setMode(null)} disabled={busy}>
                Indietro
              </button>
              {mode === "reply" ? (
                <button className="btn btn-primary" onClick={() => void decide(false)} disabled={busy || !why.trim()}>
                  <MessageSquare className="size-4" /> Invia
                </button>
              ) : (
                <button className="btn" onClick={() => void decide(false)} disabled={busy}>
                  <X className="size-4" /> Rifiuta
                </button>
              )}
            </>
          ) : (
            <>
              <span className="flex-1 text-xs text-zinc-500">
                Niente è stato scritto.{" "}
                {p.kind === "shell" ? `Approvando, Skipper esegue il comando sul server e passa l'output ${aName(name)}.` : p.kind === "sql" ? "Approvando, le istruzioni girano in una transazione." : p.kind === "file" ? "Approvando, Skipper salva una copia dei file e li scrive tutti o nessuno." : p.kind === "api" ? `Approvando, Skipper invia la richiesta con le credenziali dell'ambiente e passa la risposta ${aName(name)}.` : p.kind === "nodered_action" ? noderedAction(p).footer : p.kind === "nodered" ? "Approvando, Skipper salva una copia dei flussi (la trovi in «Copie dei flussi» della risorsa) e fa il deploy: ripartono solo i flussi modificati. Se nel frattempo qualcuno ha fatto un deploy dall'editor, non cambia nulla." : "Approvando, i comandi vengono eseguiti in ordine."}
              </span>
              <button className="btn" onClick={() => setMode("reject")} disabled={busy}>
                <X className="size-4" /> Rifiuta…
              </button>
              <button className="btn" onClick={() => setMode("reply")} disabled={busy} title={`Scrivi ${aName(name)} senza approvare né rifiutare: una domanda o una precisazione. Risponde e, se serve, ripropone`}>
                <MessageSquare className="size-4" /> Rispondi…
              </button>
              <button className={`btn ${p.production || risk || strict || sudoOn ? "btn-danger" : "btn-primary"}`} onClick={() => void decide(true)} disabled={busy || (p.kind === "sql" && !sql.trim()) || (p.kind === "shell" && !command.trim())}>
                {touchId ? <Fingerprint className="size-4" /> : <Check className="size-4" />} {p.kind === "shell" ? (edited ? "Esegui con le modifiche" : p.production ? "Esegui su PRODUZIONE" : "Esegui") : p.production ? "Applica su PRODUZIONE" : edited ? "Approva con le modifiche" : "Approva"}
              </button>
            </>
          )}
        </footer>
      </div>
    </div>
  );
}

const RISK: Record<string, { label: string; box: string; badge: string }> = {
  read: { label: "Lettura", box: "border-emerald-300 bg-emerald-50/60 dark:border-emerald-900 dark:bg-emerald-950/20", badge: "bg-emerald-600 text-white" },
  ask: { label: "Modifica", box: "border-amber-300 bg-amber-50/60 dark:border-amber-900 dark:bg-amber-950/20", badge: "bg-amber-500 text-white" },
  warn: { label: "Pericoloso", box: "border-red-400 bg-red-50/70 dark:border-red-900 dark:bg-red-950/30", badge: "bg-red-600 text-white" },
};

const ROOTS = new Set(["sudo", "su", "doas", "pkexec", "runuser"]);

/** The command in colour: sudo, operators (pipes, redirections, ;, &&), options, strings. */
function ShellHighlight({ cmd }: { cmd: string }) {
  const out: ReactNode[] = [];
  const re = /(\s+)|('[^']*'?|"(?:[^"\\]|\\.)*"?)|(\|\||&&|\$\(|`|[|;&<>]+)|([^\s|;&<>'"`]+)/g;
  let first = true;
  let m: RegExpExecArray | null;
  let i = 0;
  while ((m = re.exec(cmd))) {
    const [t, space, str, op, word] = m;
    let cls = "";
    if (space) cls = "";
    else if (str) cls = "text-emerald-700 dark:text-emerald-400";
    else if (op) cls = "font-bold text-amber-600 dark:text-amber-400";
    else if (word && ROOTS.has(word.split("/").pop()!)) cls = "rounded bg-red-600 px-0.5 font-bold text-white";
    else if (word?.startsWith("-")) cls = "text-sky-700 dark:text-sky-400";
    else if (first) cls = "font-bold";
    if (op) first = true;
    else if (word && !ROOTS.has(word.split("/").pop()!) && !word.startsWith("-") && !/^\w+=/.test(word)) first = false;
    out.push(cls ? <span key={i++} className={cls}>{t}</span> : t);
  }
  return <>{out}</>;
}

function FileItem({ it, text, proposed, onChange }: { it: ProposalItem; text: string; proposed: string; onChange: (t: string) => void }) {
  const pane = usePaneSize("proposalFile", { axis: "y", def: 300, min: 120, max: 900 });
  const isNew = !!it.before?.isNew;
  const changed = text !== proposed;
  return (
    <div className="rounded border border-zinc-200 dark:border-zinc-800">
      <div className="flex items-center gap-2 border-b border-zinc-200 bg-zinc-50 px-2 py-1 text-[11px] dark:border-zinc-800 dark:bg-zinc-900">
        <FileCode2 className="size-3.5 shrink-0 text-zinc-500" />
        <span className="min-w-0 flex-1 font-mono break-all select-text">{it.text}</span>
        {isNew && <span className="shrink-0 rounded bg-emerald-600 px-1.5 font-semibold text-white">file nuovo</span>}
        {changed && <span className="rounded bg-amber-500/20 px-1 text-[10px] text-amber-700 dark:text-amber-400">modificato da te</span>}
        {changed && (
          <button className="text-[11px] text-sky-600 hover:underline" onClick={() => onChange(proposed)}>
            ripristina
          </button>
        )}
      </div>
      <div className="relative" style={{ height: pane.size }}>
        {pane.handle}
        <FileDiff name={it.text} before={String(it.before?.old ?? "")} value={text} onChange={onChange} editable height="100%" />
      </div>
    </div>
  );
}

function Item({ it, kind }: { it: ProposalItem; kind: AgentProposal["kind"] }) {
  const b = it.before;
  return (
    <div className="rounded border border-zinc-200 dark:border-zinc-800">
      <div className="flex items-center gap-2 border-b border-zinc-200 bg-zinc-50 px-2 py-1 font-mono text-[11px] dark:border-zinc-800 dark:bg-zinc-900">
        <span className="min-w-0 flex-1 break-all select-text">{it.text}</span>
        {it.count != null && <span className={`shrink-0 rounded px-1.5 font-sans font-semibold ${it.count > 50 ? "bg-red-600 text-white" : "bg-zinc-200 dark:bg-zinc-700"}`}>{it.count} {kind === "nodered" ? (it.count === 1 ? "nodo" : "nodi") : it.count === 1 ? "riga" : "righe"}</span>}
      </div>
      {it.note && <p className="px-2 py-1 text-xs text-zinc-500">{it.note}</p>}
      {kind === "sql" && b?.columns && b.rows && b.rows.length > 0 && (
        <div className="max-h-48 overflow-auto">
          <table className="w-full font-mono text-[11px] select-text">
            <thead className="sticky top-0 bg-white dark:bg-zinc-900">
              <tr>
                {b.columns.map((c) => (
                  <th key={c} className="border-b border-zinc-200 px-2 py-0.5 text-left font-semibold whitespace-nowrap dark:border-zinc-800">
                    {c}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {b.rows.map((r, i) => (
                <tr key={i} className="border-b border-zinc-100 dark:border-zinc-900">
                  {r.map((v, j) => (
                    <td key={j} className="max-w-64 truncate px-2 py-0.5 whitespace-nowrap" title={v ?? "NULL"}>
                      {v ?? <span className="text-zinc-400">NULL</span>}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
          {b.truncated && <p className="px-2 py-1 text-[11px] text-zinc-500">… le prime {b.rows.length}</p>}
        </div>
      )}
      {kind === "api" && b && (
        <div className="px-2 py-1 font-mono text-[11px] select-text">
          {Array.isArray(b.headers) && b.headers.length > 0 && <pre className="whitespace-pre-wrap text-zinc-500">{(b.headers as string[]).join("\n")}</pre>}
          {typeof b.body === "string" && b.body && <pre className="mt-1 max-h-64 overflow-auto whitespace-pre-wrap">{b.body}</pre>}
          {!b.body && <p className="text-zinc-500">senza body</p>}
        </div>
      )}
      {kind === "nodered" && b && <NodeRedDiff b={b} />}
      {kind === "nodered_action" && b && b.action === "module" && (
        <p className="px-2 py-1 font-mono text-[11px] select-text">
          {String(b.module)}: {b.installed ? `installato ${String(b.installed)}` : "non installato"} → {b.version ? String(b.version) : "ultima versione"}
        </p>
      )}
      {kind === "nodered_action" && b && b.action === "test" && (
        <div className="px-2 py-1 text-[11px] select-text">
          {Array.isArray(b.cases) && <p>Casi: {(b.cases as string[]).join(", ")}</p>}
          {Array.isArray(b.notes) &&
            (b.notes as string[]).map((n, i) => (
              <p key={i} className={n.startsWith("NON isolati") ? "font-semibold text-red-700 dark:text-red-400" : "text-zinc-500"}>
                {n}
              </p>
            ))}
        </div>
      )}
      {kind === "nodered_action" && b && Array.isArray(b.sends) && (
        <div className="px-2 py-1 font-mono text-[11px] select-text">
          {(b.sends as { property: string; value: unknown; type: unknown }[]).map((x) => (
            <div key={x.property} className="flex gap-2">
              <span className="text-zinc-500">{x.property}</span>
              <span className="min-w-0 flex-1 break-all whitespace-pre-wrap">{typeof x.value === "string" ? x.value : JSON.stringify(x.value)}</span>
              {typeof x.type === "string" && x.type && <span className="text-zinc-400">{x.type}</span>}
            </div>
          ))}
        </div>
      )}
      {kind === "redis" && b && (
        <div className="px-2 py-1 font-mono text-[11px] select-text">
          <span className="text-zinc-500">
            tipo {String(b.kind ?? "?")} · TTL {typeof b.ttlMs === "number" ? (b.ttlMs < 0 ? "nessuno" : `${Math.round(b.ttlMs / 1000)} s`) : "?"} · lunghezza {String(b.length ?? "?")}
          </span>
          <pre className="mt-1 max-h-32 overflow-auto whitespace-pre-wrap">{JSON.stringify(b.value ?? b.items ?? b, null, 1).slice(0, 2000)}</pre>
        </div>
      )}
    </div>
  );
}

/** Texts of an action on a Node-RED resource (`before.action` of its item). */
function noderedAction(p: AgentProposal): { title: string; header: string; footer: string } {
  const action = p.items[0]?.before?.action;
  if (action === "test")
    return {
      title: "chiede di eseguire i test di un flusso Node-RED",
      header: "I test",
      footer: "Approvando, Skipper copia il flusso in un tab temporaneo, manda i messaggi dei casi e poi toglie il tab: il flusso vero non cambia e gli altri flussi non ripartono.",
    };
  if (action === "module")
    return {
      title: "propone di installare o aggiornare un modulo di Node-RED",
      header: "Il modulo",
      footer: "Approvando, Node-RED scarica il modulo da npm e lo installa. Un modulo aggiornato si usa dopo il riavvio di Node-RED.",
    };
  return { title: "chiede di avviare un nodo inject di Node-RED", header: "Cosa manda", footer: "Approvando, Skipper preme il pulsante del nodo inject, come nell'editor: il flusso parte subito." };
}

/** One flow of a Node-RED proposal (or of a copy of the flows): nodes added, removed, and the properties changed (before → after). */
export function NodeRedDiff({ b }: { b: Record<string, unknown> }) {
  const added = (b.added as string[] | undefined) ?? [];
  const removed = (b.removed as string[] | undefined) ?? [];
  const changed = (b.changed as { id: string; label: string; fields: [string, string, string][] }[] | undefined) ?? [];
  return (
    <div className="flex flex-col gap-1 px-2 py-1 text-xs select-text">
      {added.length > 0 && (
        <p>
          <span className="font-semibold text-emerald-700 dark:text-emerald-400">Nuovi:</span> {added.join(", ")}
        </p>
      )}
      {removed.length > 0 && (
        <p>
          <span className="font-semibold text-red-700 dark:text-red-400">Rimossi:</span> {removed.join(", ")}
        </p>
      )}
      {changed.map((n) => (
        <div key={n.id}>
          <p className="font-semibold">{n.label}</p>
          {n.fields.map(([k, before, after]) => (
            <div key={k} className="ml-3 grid grid-cols-[minmax(4rem,auto)_1fr_1fr] gap-2 font-mono text-[11px]">
              <span className="text-zinc-500">{k}</span>
              <pre className="max-h-40 overflow-auto rounded bg-red-50 px-1 whitespace-pre-wrap dark:bg-red-950/30">{before}</pre>
              <pre className="max-h-40 overflow-auto rounded bg-emerald-50 px-1 whitespace-pre-wrap dark:bg-emerald-950/30">{after}</pre>
            </div>
          ))}
        </div>
      ))}
    </div>
  );
}
