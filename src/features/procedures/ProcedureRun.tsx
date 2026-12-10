/** Run of a procedure: the server and the values (menus filled by the procedure's sources), then the steps live. */
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Bot, FlaskConical, CircleCheck, CircleX, ClipboardCopy, FilePlus, Hand, Loader2, Mail, MinusCircle, Paperclip, Play, RotateCcw, SearchCode, Sparkles, Square, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { agentApi, api, errMsg, investigationApi, type ConnectionConfig, type ServerConfig } from "../../lib/api";
import { AppPicker } from "../laravel/AppPicker";
import { laravelApps } from "../laravel/apps";
import { useAiBlocked } from "../ai/AiButton";
import { openAiPanel } from "../ai/AiPanel";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { agentTabTitle, navigate } from "../../lib/nav";
import { elementAtDrop } from "../../lib/nativeDrop";
import { LOCAL_ID } from "../local/LocalWorkspace";
import { ConnectionPicker } from "../sinlog/ConnectionPicker";
import { ServerSelect } from "../sinlog/ServerSelect";
import { askSudoPassword } from "../sinlog/services";
import { choices, procApi, suggest, type Param, type Prepared, type Procedure, type ProcedureInfo, type RenderedMessage, type RunEvent, type StepStatus } from "./procApi";

export const STATUS_ICON: Record<StepStatus, React.ReactNode> = {
  pending: <span className="inline-block size-3.5 shrink-0 rounded-full border border-zinc-300 dark:border-zinc-600" />,
  running: <Loader2 className="size-3.5 shrink-0 animate-spin text-sky-600" />,
  ok: <CircleCheck className="size-3.5 shrink-0 text-emerald-600" />,
  confirmed: <Hand className="size-3.5 shrink-0 text-emerald-600" />,
  failed: <CircleX className="size-3.5 shrink-0 text-red-600" />,
  skipped: <MinusCircle className="size-3.5 shrink-0 text-zinc-400" />,
};

export const STATUS_LABEL: Record<StepStatus, string> = { pending: "da fare", running: "in corso", ok: "ok", confirmed: "confermato", failed: "fallito", skipped: "saltato" };

export const RUN_LABEL: Record<string, string> = { ok: "completata", failed: "con errori", cancelled: "fermata", interrupted: "interrotta", running: "in corso", waiting: "in attesa" };

interface StepView {
  status: StepStatus;
  command: string;
  output: string;
  why: string | null;
  elapsedMs: number;
  exitCode: number | null;
}

interface ServerRun {
  serverId: string;
  name: string;
  production: boolean;
  runId: string | null;
  steps: StepView[];
  status: string | null;
  why: string | null;
  report: string;
  message: RenderedMessage | null;
  resumeFrom: number | null;
}

type Value = string | boolean | { value: string; sub: string[] }[];

const label = (p: Param) => p.label || p.name;

function initialValues(proc: Procedure, prepared: Prepared | null): Record<string, Value> {
  const out: Record<string, Value> = {};
  for (const p of proc.params ?? []) {
    if (p.type === "bool") out[p.name] = false;
    else if (p.type === "multi") out[p.name] = [];
    else if (p.type === "password") out[p.name] = "";
    else if (p.type === "enum") {
      const opts = p.options?.length ? p.options : (prepared?.choices?.[p.name] ?? choices(prepared?.values ?? {}, p.source)).map((c) => c.value);
      out[p.name] = p.default && opts.includes(p.default) ? p.default : (opts[0] ?? "");
    } else out[p.name] = p.default ?? "";
  }
  return out;
}

/** What the panel holds: a run in progress, or a message for the customer not saved anywhere. */
export type RunState = "idle" | "running" | "message";

/** Leaving a message unread loses the password it contains: asked before. */
/** How Claude Code investigates a failed procedure (the guide of its investigation). */
const FAILURE_GUIDE = `1. La «segnalazione» qui sopra non viene da un cliente: è il rapporto di una procedura di Skipper fallita su questo server (passi fissi lanciati via SSH), con il passo fallito, il suo output e la sua definizione. Individua la riga d'errore vera (non il rumore) e cosa stava facendo il passo.
2. Verifica sul server con letture (shell_exec): stato dei container o dei servizi, log, file e configurazioni citati, rete verso i servizi esterni (repository, pacchetti, API). Non rilanciare i passi della procedura.
3. Classifica: errore passeggero (basta «Riprova» in Skipper), dati sbagliati, procedura da correggere (indica la modifica al file TOML), problema esterno da sistemare fuori dalla procedura (repository, permessi, configurazione).
4. Le correzioni le proponi, con il motivo: dati con propose_sql o propose_redis, file con propose_file; un comando da lanciare scrivilo all'utente. Prima riassumi cosa hai trovato.
5. Alla fine scrivi un riepilogo: causa, prove (righe di log e output), cosa è stato corretto o resta da fare, e se ora si può rilanciare la procedura. Niente bozza di risposta al cliente.`;

const AI_ERRORS_KEY = "procedures:aiErrors";
/** «Analizza gli errori con Claude»: a failed run opens the Assistente on it by itself (default on). */
export function aiErrorsOn(): boolean {
  try {
    return localStorage.getItem(AI_ERRORS_KEY) !== "0";
  } catch {
    return true;
  }
}
export function setAiErrorsOn(on: boolean) {
  try {
    localStorage.setItem(AI_ERRORS_KEY, on ? "1" : "0");
  } catch {
    /* not persisted */
  }
}

/** Last `n` lines of a text. */
const lastLines = (t: string, n: number) => t.split("\n").slice(-n).join("\n");

export const confirmDropMessage = () =>
  confirmDialog({ title: "Testo per il cliente non salvato", body: "Il testo con la password non viene salvato da Skipper: chiudendo lo perdi. L'hai già copiato?", confirmLabel: "Sì, chiudi", danger: true });

export function ProcedureRun({ info, proc, connections, serverId: initialServer, onClose, onFinished, onState }: { info: ProcedureInfo; proc: Procedure; connections: ConnectionConfig[]; serverId?: string; onClose: () => void; onFinished: () => void; onState: (s: RunState) => void }) {
  const multi = info.multiServer;
  const [picked, setPicked] = useState<Set<string>>(new Set(initialServer ? [initialServer] : []));
  const single = [...picked][0] ?? "";
  const [prepared, setPrepared] = useState<Prepared | null>(null);
  const [preparing, setPreparing] = useState(false);
  const [values, setValues] = useState<Record<string, Value>>(() => initialValues(proc, null));
  /** Fields the user typed into (a suggestion no longer overwrites them). */
  const touched = useRef<Set<string>>(new Set());
  const [ntfy, setNtfy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [runs, setRuns] = useState<ServerRun[] | null>(null);
  const [running, setRunning] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const jobRef = useRef<string | null>(null);
  const aiBlock = useAiBlocked();
  /** Runs already given to the Assistente (once each). */
  const analyzed = useRef<Set<string>>(new Set());
  const [investigating, setInvestigating] = useState<string | null>(null);
  // «Usa Claude Code del Mac»: a request and files instead of the values.
  const [claudeAvail, setClaudeAvail] = useState(false);
  const [useClaude, setUseClaude] = useState(false);
  const [request, setRequest] = useState("");
  const [files, setFiles] = useState<string[]>([]);
  const [launched, setLaunched] = useState(false);
  // «Prova senza scrivere»: the outcome for the values as they are now (cleared when they change).
  const [dry, setDry] = useState<{ steps: { title: string; ok: boolean; why: string | null }[]; notRun: string[]; error: string | null } | null>(null);
  const [dryBusy, setDryBusy] = useState(false);
  /** The Laravel app of `{app}`, when the procedure uses it and the only server chosen has more than one ("" = the default). */
  const [servers, setServers] = useState<ServerConfig[]>([]);
  useEffect(() => void api.listServers().then(setServers, () => {}), []);
  const [app, setApp] = useState("");
  const apps = useMemo(() => {
    const s = proc.requires_app && picked.size === 1 ? servers.find((x) => x.id === single) : undefined;
    return s ? laravelApps(s, connections.filter((c) => c.serverId === s.id && c.id !== s.id)) : [];
  }, [proc.requires_app, picked.size, servers, single, connections]);
  useEffect(() => setApp(""), [single]);
  const appArg = apps.length > 1 && app ? app : null;
  useEffect(() => setDry(null), [values, single, app]);
  const [dropping, setDropping] = useState(false);
  const dropRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    void agentApi.detectLocal().then((v) => setClaudeAvail(!!v), () => setClaudeAvail(false));
  }, []);
  const addFiles = (paths: string[]) => setFiles((f) => [...f, ...paths.filter((p) => !f.includes(p))]);
  // Files dragged from the Finder onto the Claude Code box (the HTML drop sees no paths).
  useEffect(() => {
    if (!useClaude) return;
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    const inside = (x: number, y: number) => elementAtDrop(x, y, dropRef.current) != null;
    try {
      getCurrentWebview()
        .onDragDropEvent((ev) => {
          const p = ev.payload;
          if (p.type === "enter" || p.type === "over") setDropping(inside(p.position.x, p.position.y));
          else if (p.type === "leave") setDropping(false);
          else if (p.type === "drop") {
            setDropping(false);
            if (inside(p.position.x, p.position.y)) addFiles(p.paths);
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
  }, [useClaude]);

  const launchClaude = async () => {
    setError(null);
    if (!single) return setError("Scegli il server");
    if (!request.trim() && !files.length) return setError("Scrivi cosa deve fare Claude Code o allega almeno un file");
    const server = connections.find((c) => c.id === single);
    const ok = await confirmDialog({
      title: server?.production ? "⚠️ Claude Code su un server di PRODUZIONE" : "Avviare Claude Code del Mac?",
      body: `Claude Code parte nel terminale di Questo Mac con la richiesta e ${files.length ? `${files.length} file` : "nessun file"}, partendo da «${proc.title}» su ${server?.name ?? single}.\n\nPuò leggere i file allegati e le procedure, controllare i dati sul server senza scrivere e farti domande nel terminale. Non scrive nulla da solo: quando ha preparato tutto, Skipper ti mostra il lotto da approvare (una sola volta) e poi lo esegue. Le password le genera Skipper e Claude non le vede.`,
      confirmLabel: "Avvia Claude Code",
      danger: !!server?.production,
    });
    if (!ok) return;
    try {
      const l = await procApi.agentLaunch(single, info.source, info.id, request, files);
      setLaunched(true);
      navigate({ type: "terminal", connId: LOCAL_ID, command: l.command, agentSession: l.id, title: agentTabTitle(server?.name ?? "procedure") });
    } catch (e) {
      setError(errMsg(e));
    }
  };
  const hasMessage = !!runs?.some((r) => r.message);
  useEffect(() => onState(running ? "running" : hasMessage ? "message" : "idle"), [running, hasMessage, onState]);
  useEffect(() => () => onState("idle"), [onState]);
  const needsPrepare = !multi && ((proc.sources?.length ?? 0) > 0 || (proc.preconditions?.length ?? 0) > 0);

  // Sources and preconditions on the chosen server.
  useEffect(() => {
    setPrepared(null);
    if (!single || multi) return;
    let alive = true;
    setPreparing(true);
    procApi
      .prepare(single, info.source, info.id, appArg)
      .then((p) => {
        if (!alive) return;
        setPrepared(p);
        setValues((v) => {
          const init = initialValues(proc, p);
          // Keep what was typed; menus get a valid value.
          const out = { ...init };
          for (const [k, x] of Object.entries(v)) if (touched.current.has(k)) out[k] = x;
          return out;
        });
      })
      .catch((e) => alive && setPrepared({ values: {}, checks: [], error: errMsg(e), production: false, appPath: null }))
      .finally(() => alive && setPreparing(false));
    return () => {
      alive = false;
    };
  }, [single, multi, info.source, info.id, proc, appArg]);

  const set = (name: string, v: Value) => {
    touched.current.add(name);
    setValues((old) => {
      const next = { ...old, [name]: v };
      // Suggested fields follow the others until typed into.
      for (const p of proc.params ?? []) if (p.suggest && !touched.current.has(p.name)) next[p.name] = suggest(p.suggest, next as Record<string, unknown>);
      return next;
    });
  };

  const blocked = prepared?.error || prepared?.checks.some((c) => !c.ok);
  const missing = useMemo(
    () =>
      (proc.params ?? [])
        .filter((p) => p.required !== false && p.type !== "bool" && !(p.type === "password" && p.generate))
        .filter((p) => {
          const v = values[p.name];
          return Array.isArray(v) ? v.length === 0 : !String(v ?? "").trim();
        })
        .map(label),
    [proc, values],
  );

  const onEvent = (e: RunEvent) => {
    setRuns((rs) => {
      if (!rs) return rs;
      const out = rs.map((r) => ({ ...r, steps: [...r.steps] }));
      const r = out.find((x) => x.serverId === ("serverId" in e ? e.serverId : "")) ?? (e.event === "serverEnd" && !e.serverId ? out[0] : undefined);
      if (!r) return out;
      switch (e.event) {
        case "serverStart":
          r.runId = e.runId;
          r.name = e.serverName;
          r.production = e.production;
          r.status = "running";
          break;
        case "stepStart":
          r.steps[e.step] = { ...r.steps[e.step], status: "running", command: e.command, output: "", why: null };
          break;
        case "output":
          r.steps[e.step] = { ...r.steps[e.step], output: (r.steps[e.step].output + e.text).slice(-200_000) };
          break;
        case "stepEnd":
          r.steps[e.step] = { ...r.steps[e.step], status: e.status, why: e.why, elapsedMs: e.elapsedMs, exitCode: e.exitCode };
          if (e.status === "failed") setOpen(`${r.serverId}:${e.step}`);
          break;
        case "serverEnd":
          r.status = e.status;
          r.why = e.why;
          r.report = e.report || r.report;
          r.message = e.message;
          r.resumeFrom = e.resumeFrom;
          if (e.runId) r.runId = e.runId;
          break;
      }
      return out;
    });
    if (e.event === "waiting") void answerWait(e);
    if (e.event === "finished") {
      setRunning(false);
      jobRef.current = null;
      onFinished();
    }
  };

  const answerWait = async (e: Extract<RunEvent, { event: "waiting" }>) => {
    const job = jobRef.current;
    if (!job) return;
    const step = proc.steps[e.step];
    if (e.kind === "confirm") {
      const ok = await confirmDialog({ title: step?.title || "Conferma", body: e.text || "Continuare con i passi successivi?", confirmLabel: "Continua" });
      await procApi.answer(job, { ok });
    } else {
      const srv = connections.find((c) => c.id === e.serverId);
      const v = await askSudoPassword({ server: srv?.name, user: srv?.ssh?.user, message: e.text, wrong: e.wrong });
      await procApi.answer(job, v ? { ok: true, password: v.password, remember: v.remember } : { ok: false });
    }
  };

  const blank = (ids: string[]): ServerRun[] =>
    ids.map((id) => {
      const c = connections.find((x) => x.id === id);
      return { serverId: id, name: c?.name ?? id, production: !!c?.production, runId: null, steps: proc.steps.map(() => ({ status: "pending", command: "", output: "", why: null, elapsedMs: 0, exitCode: null })), status: null, why: null, report: "", message: null, resumeFrom: null };
    });

  const dryRun = async () => {
    setError(null);
    if (!single) return setError("Scegli il server");
    if (missing.length) return setError(`Manca: ${missing.join(", ")}`);
    setDryBusy(true);
    try {
      const r = await procApi.dryRun(single, info.source, info.id, values as Record<string, unknown>, appArg);
      setDry({ ...r, error: null });
    } catch (e) {
      setDry({ steps: [], notRun: [], error: errMsg(e) });
    } finally {
      setDryBusy(false);
    }
  };

  const start = async () => {
    setError(null);
    const ids = multi ? [...picked] : single ? [single] : [];
    if (!ids.length) return setError("Scegli il server");
    if (missing.length) return setError(`Manca: ${missing.join(", ")}`);
    const servers = ids.map((id) => connections.find((c) => c.id === id)).filter((c): c is ConnectionConfig => !!c);
    const prod = servers.filter((s) => s.production);
    if (prod.length && proc.production === "forbid") return setError("Questa procedura non si esegue sui server di produzione");
    let cmds: string[] = [];
    try {
      cmds = await procApi.preview(ids[0], info.source, info.id, { ...(prepared?.values ?? {}), ...values, server: { id: ids[0], name: servers[0]?.name } }, appArg);
    } catch (e) {
      return setError(errMsg(e));
    }
    const body = `${cmds.map((c, i) => `${i + 1}. ${c}`).join("\n")}\n\nsu: ${servers.map((s) => s.name + (s.production ? " (PROD)" : "")).join(", ")}${info.source === "draft" ? "\n\nÈ una bozza: non è ancora nel repository." : info.changed ? "\n\nIl file ha modifiche non pubblicate." : ""}`;
    // production = "allow": the run is meant for production too, so no PRODUZIONE warning (the log stays).
    const ok = prod.length && proc.production !== "allow"
      ? await confirmProd({ action: `Eseguire «${proc.title}»`, target: prod.map((s) => s.name).join("», «"), detail: body, button: "Esegui" })
      : await confirmDialog({ title: `Eseguire «${proc.title}»?`, body, confirmLabel: "Esegui", danger: false });
    if (!ok) return;
    setRuns(blank(ids));
    setOpen(null);
    setRunning(true);
    try {
      jobRef.current = await procApi.start(ids, info.source, info.id, values as Record<string, unknown>, ntfy, onEvent, appArg);
    } catch (e) {
      setRunning(false);
      setError(errMsg(e));
    }
  };

  const resume = async (r: ServerRun) => {
    if (!r.runId || r.resumeFrom == null) return;
    const from = r.resumeFrom;
    // Resumed under the same id: a new failure is analysed again.
    analyzed.current.delete(r.runId);
    setRuns((rs) => rs && rs.map((x) => (x.serverId === r.serverId ? { ...x, status: "running", why: null, message: null, steps: x.steps.map((s, i) => (i >= from ? { ...s, status: "pending", why: null, output: "" } : s)) } : x)));
    setRunning(true);
    try {
      jobRef.current = await procApi.resume(r.runId, from, onEvent);
    } catch (e) {
      setRunning(false);
      setError(errMsg(e));
    }
  };

  /** What Claude gets for a failed run: the report (masked), then the failed steps with all their output and their definition. */
  const failureContext = (r: ServerRun) => {
    const parts = [r.report || `Procedura «${proc.title}» su ${r.name}${r.production ? " (PRODUZIONE)" : ""}: ${r.why ?? "con errori"}`];
    r.steps.forEach((s, i) => {
      if (s.status !== "failed") return;
      const st = proc.steps[i];
      parts.push(`## Passo ${i + 1} fallito: ${st?.title ?? ""}`);
      if (s.why) parts.push(`Motivo: ${s.why}`);
      if (s.exitCode != null) parts.push(`Codice di uscita: ${s.exitCode}`);
      if (s.command) parts.push("Comando eseguito:\n```\n" + s.command + "\n```");
      if (s.output.trim()) parts.push("Output (ultime 300 righe):\n```\n" + lastLines(s.output.trimEnd(), 300) + "\n```");
      // The definition (a template: values and secrets are not in it).
      if (st) parts.push("Definizione del passo nella procedura:\n```json\n" + JSON.stringify(st, null, 2) + "\n```");
    });
    return parts.join("\n\n");
  };

  const analyze = (r: ServerRun) => {
    if (r.runId) analyzed.current.add(r.runId);
    openAiPanel({ title: `Errore in «${proc.title}»`, task: "procedureFailure", context: failureContext(r), contextLabel: `esecuzione su ${r.name}: rapporto, passo fallito e output`, production: r.production });
  };

  // A run ended with errors (not stopped by the user): the Assistente looks at it by itself, once.
  useEffect(() => {
    if (running || aiBlock || !aiErrorsOn() || !runs) return;
    const r = runs.find((x) => x.status === "failed" && x.runId && !analyzed.current.has(x.runId) && x.steps.some((s) => s.status === "failed"));
    if (r) analyze(r);
  }, [runs, running, aiBlock]); // eslint-disable-line react-hooks/exhaustive-deps

  /** «Indaga con Claude Code»: an investigation with the failed run, Claude Code of this Mac on the server (commands that write need approval). */
  const investigate = async (r: ServerRun) => {
    const srv = connections.find((c) => c.id === r.serverId);
    if (!srv) return;
    const ok = await confirmDialog({
      title: `Indagare l'errore con Claude Code del Mac su «${srv.name}»?`,
      body: `Claude Code parte nel terminale di Questo Mac con il rapporto dell'esecuzione e il passo fallito, e raggiunge il server solo con gli strumenti di Skipper. Può leggere log, file e dati; i comandi che non sono semplici letture li approvi tu, uno per uno.\n\nL'indagine resta tra le Indagini del server.${srv.production ? "\n\nÈ un server di PRODUZIONE." : ""}`,
      confirmLabel: "Avvia Claude Code",
      danger: !!srv.production,
    });
    if (!ok) return;
    setInvestigating(r.serverId);
    try {
      const text = failureContext(r);
      const inv = await investigationApi.save({
        serverId: r.serverId,
        title: `Procedura fallita: ${proc.title}`,
        text,
        mask: true,
        sentText: await investigationApi.mask(text),
        guide: FAILURE_GUIDE,
      });
      // Not started (agents switched off on the server…): the investigation goes too.
      const l = await investigationApi.launchLocal(inv.id).catch(async (e) => {
        await investigationApi.remove(inv.id).catch(() => {});
        throw e;
      });
      window.dispatchEvent(new Event("connector:agent-started"));
      navigate({ type: "terminal", connId: LOCAL_ID, command: l.command, agentSession: l.id, firstMessage: l.firstMessage ?? undefined, braveServer: r.serverId, title: agentTabTitle(srv.name) });
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setInvestigating(null);
    }
  };

  const mail = (m: RenderedMessage) => void openUrl(`mailto:${encodeURIComponent(m.to)}?subject=${encodeURIComponent(m.subject)}&body=${encodeURIComponent(m.body)}`).catch((e) => setError(errMsg(e)));

  const field = (p: Param) => {
    const v = values[p.name];
    const help = p.help && <p className="mt-0.5 text-xs text-zinc-500">{p.help}</p>;
    const head = (
      <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
        {label(p)}
        {p.required === false && <span className="font-normal text-zinc-400"> (facoltativo)</span>}
      </span>
    );
    switch (p.type) {
      case "bool":
        return (
          <label key={p.name} className="flex items-center gap-2 text-sm">
            <input type="checkbox" checked={v === true} onChange={(e) => set(p.name, e.target.checked)} /> {label(p)}
          </label>
        );
      case "password":
        return (
          <div key={p.name}>
            {head}
            {p.generate ? (
              <p className="text-sm text-zinc-500">{p.help || `Generata da Skipper (${p.generate.length} caratteri): la vedi alla fine.`}</p>
            ) : (
              <input type="password" className="field" value={String(v ?? "")} onChange={(e) => set(p.name, e.target.value)} />
            )}
            {!p.generate && help}
          </div>
        );
      case "enum": {
        const opts = p.options?.length ? p.options.map((o) => ({ value: o, label: o })) : (prepared?.choices?.[p.name] ?? choices(prepared?.values ?? {}, p.source));
        return (
          <label key={p.name} className="block">
            {head}
            <select className="field" value={String(v ?? "")} onChange={(e) => set(p.name, e.target.value)}>
              {!opts.length && <option value="">{preparing ? "lettura dal server…" : "(nessuna scelta)"}</option>}
              {opts.map((o) => (
                <option key={o.value} value={o.value}>
                  {o.label}
                </option>
              ))}
            </select>
            {help}
          </label>
        );
      }
      case "multi": {
        const opts = prepared?.choices?.[p.name] ?? choices(prepared?.values ?? {}, p.source);
        const subs = choices(prepared?.values ?? {}, p.sub_source);
        const items = (Array.isArray(v) ? v : []) as { value: string; sub: string[] }[];
        const toggle = (value: string, on: boolean) => set(p.name, on ? [...items, { value, sub: [] }] : items.filter((x) => x.value !== value));
        const toggleSub = (value: string, s: string, on: boolean) => set(p.name, items.map((x) => (x.value === value ? { ...x, sub: on ? [...x.sub, s] : x.sub.filter((y) => y !== s) } : x)));
        return (
          <div key={p.name}>
            {head}
            {!opts.length && <p className="text-xs text-zinc-500">{preparing ? "lettura dal server…" : "nessuna scelta"}</p>}
            <ul className="mt-1 space-y-1">
              {opts.map((o) => {
                const it = items.find((x) => x.value === o.value);
                return (
                  <li key={o.value} className="rounded border border-zinc-200 px-2 py-1 dark:border-zinc-800">
                    <label className="flex items-center gap-2 text-sm">
                      <input type="checkbox" checked={!!it} onChange={(e) => toggle(o.value, e.target.checked)} />
                      {o.label} <code className="text-xs text-zinc-500">{o.value}</code>
                    </label>
                    {it && o.sub && (
                      <div className="mt-1 ml-6 flex flex-wrap gap-x-3 gap-y-1">
                        {subs.map((s) => (
                          <label key={s.value} className="flex items-center gap-1 text-xs">
                            <input type="checkbox" checked={it.sub.includes(s.value)} onChange={(e) => toggleSub(o.value, s.value, e.target.checked)} /> {s.label}
                          </label>
                        ))}
                        {!it.sub.length && <span className="text-xs text-amber-600">scegli almeno una sezione</span>}
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
            {help}
          </div>
        );
      }
      default:
        return (
          <label key={p.name} className="block">
            {head}
            {p.type === "text" ? (
              <textarea className="field h-20 resize-y" value={String(v ?? "")} onChange={(e) => set(p.name, e.target.value)} />
            ) : (
              <input className="field" type={p.type === "email" ? "email" : "text"} maxLength={p.max} value={String(v ?? "")} onChange={(e) => set(p.name, e.target.value)} />
            )}
            {help}
          </label>
        );
    }
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800">
        <Play className="size-4 text-sky-600" />
        <span className="flex-1 truncate font-semibold">Esegui «{proc.title}»</span>
        <button className="btn px-1.5 py-1" onClick={onClose} disabled={running} title="Chiudi">
          <X className="size-3.5" />
        </button>
      </div>
      <div className="min-h-0 flex-1 space-y-3 overflow-auto p-3">
        {error && <p className="rounded bg-red-50 p-2 text-sm whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
        {!runs && (
          <>
            <section>
              <h3 className="mb-1 text-xs font-semibold text-zinc-500 uppercase">Server</h3>
              {multi ? (
                <ConnectionPicker connections={connections} value={picked} onChange={setPicked} />
              ) : (
                <ServerSelect connections={connections} value={single} onChange={(id) => setPicked(new Set(id ? [id] : []))} />
              )}
              {apps.length > 1 && (
                <div className="mt-2 flex items-center gap-2 text-sm">
                  <span className="text-zinc-500">App Laravel</span>
                  <AppPicker apps={apps} value={app || apps[0].path} onChange={(p) => setApp(p === apps[0].path ? "" : p)} />
                </div>
              )}
            </section>
            {needsPrepare && single && (
              <section className="space-y-1 text-sm">
                {preparing && (
                  <p className="flex items-center gap-2 text-zinc-500">
                    <Loader2 className="size-3.5 animate-spin" /> Lettura dal server…
                  </p>
                )}
                {prepared?.error && <p className="rounded bg-amber-50 p-2 whitespace-pre-wrap text-amber-900 select-text dark:bg-amber-950 dark:text-amber-200">{prepared.error}</p>}
                {prepared?.checks.map((c) => (
                  <p key={c.title} className="flex items-start gap-2">
                    {c.ok ? STATUS_ICON.ok : STATUS_ICON.failed}
                    <span>
                      {c.title}
                      {c.ok ? <span className="text-zinc-500"> · {c.value}</span> : <span className="block text-red-700 dark:text-red-400">{c.message}</span>}
                    </span>
                  </p>
                ))}
              </section>
            )}
            {!multi && (
              <label
                className={`flex items-center gap-2 rounded border px-2 py-1.5 text-sm ${useClaude ? "border-violet-400 bg-violet-50 dark:border-violet-700 dark:bg-violet-950/40" : "border-zinc-200 dark:border-zinc-800"}`}
                title={claudeAvail ? "Claude Code legge la tua richiesta e i file, prepara i dati e li fa eseguire a Skipper dopo la tua approvazione" : "Claude Code non è installato su questo Mac"}
              >
                <input type="checkbox" checked={useClaude} disabled={!claudeAvail} onChange={(e) => setUseClaude(e.target.checked)} />
                <Bot className="size-4 text-violet-600" /> Usa Claude Code del Mac
                {!claudeAvail && <span className="text-xs text-zinc-500">(non trovato)</span>}
              </label>
            )}
            {useClaude ? (
              <div ref={dropRef} className={`space-y-2 rounded-lg ${dropping ? "ring-2 ring-violet-500" : ""}`}>
                <label className="block">
                  <span className="text-xs font-medium text-zinc-600 dark:text-zinc-400">Cosa deve fare</span>
                  <textarea
                    className="field h-32 resize-y"
                    placeholder={"Es.: crea gli utenti dell'elenco allegato, tutti con profilo operatore sulla sezione del loro reparto; tema chiaro."}
                    value={request}
                    onChange={(e) => setRequest(e.target.value)}
                  />
                </label>
                <div>
                  <div className="flex items-center gap-2">
                    <span className="flex-1 text-xs font-medium text-zinc-600 dark:text-zinc-400">File ({files.length})</span>
                    <button
                      className="btn text-xs"
                      onClick={() =>
                        void openDialog({ multiple: true, directory: false }).then((r) => {
                          if (r) addFiles(Array.isArray(r) ? r : [r]);
                        })
                      }
                    >
                      <FilePlus className="size-3.5" /> Aggiungi…
                    </button>
                  </div>
                  {files.length ? (
                    <ul className="mt-1 space-y-0.5">
                      {files.map((f) => (
                        <li key={f} className="flex items-center gap-1.5 text-xs">
                          <Paperclip className="size-3 shrink-0 text-zinc-500" />
                          <span className="flex-1 truncate" title={f}>
                            {f.split("/").pop()}
                          </span>
                          <button className="text-zinc-400 hover:text-red-600" onClick={() => setFiles((x) => x.filter((y) => y !== f))} title="Togli">
                            <X className="size-3" />
                          </button>
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <p className="mt-1 text-xs text-zinc-500">Trascina qui i file dal Finder (Excel, CSV, PDF, immagini, testo) o usa «Aggiungi…».</p>
                  )}
                </div>
                {launched && (
                  <p className="rounded bg-violet-50 p-2 text-xs text-violet-900 dark:bg-violet-950 dark:text-violet-200">
                    Claude Code è partito nel terminale di Questo Mac. Rispondi lì alle sue domande; quando avrà preparato le esecuzioni, Skipper ti chiederà di approvarle.
                  </p>
                )}
                <button className="btn btn-primary w-full justify-center" onClick={() => void launchClaude()} disabled={preparing || !!blocked || !single}>
                  <Bot className="size-4" /> Avvia Claude Code
                </button>
              </div>
            ) : (
              <>
                {(proc.params?.length ?? 0) > 0 && (
                  <section className="space-y-2">
                    <h3 className="text-xs font-semibold text-zinc-500 uppercase">Dati</h3>
                    {proc.params!.map(field)}
                  </section>
                )}
                <label className="flex items-center gap-1 text-xs text-zinc-500" title="Alla fine, l'esito sui topic ntfy del server (se questo Mac pubblica su ntfy); mai i dati segreti">
                  <input type="checkbox" checked={ntfy} onChange={(e) => setNtfy(e.target.checked)} /> pubblica l'esito su ntfy
                </label>
                {dry && (
                  <section className="space-y-1 rounded-lg border border-zinc-200 p-2 text-sm dark:border-zinc-800">
                    <h3 className="text-xs font-semibold text-zinc-500 uppercase">Prova senza scrivere</h3>
                    {dry.error ? (
                      <p className="flex items-start gap-2 whitespace-pre-wrap text-red-700 select-text dark:text-red-400">
                        {STATUS_ICON.failed} {dry.error}
                      </p>
                    ) : (
                      <>
                        <p className="flex items-center gap-2">{STATUS_ICON.ok} Dati e controlli</p>
                        {dry.steps.map((st, i) => (
                          <div key={i}>
                            <p className="flex items-center gap-2">
                              {st.ok ? STATUS_ICON.ok : STATUS_ICON.failed} {st.title}
                            </p>
                            {st.why && <p className="ml-5.5 text-xs whitespace-pre-wrap text-red-600 select-text">{st.why}</p>}
                          </div>
                        ))}
                        {dry.notRun.map((t, i) => (
                          <p key={i} className="flex items-center gap-2 text-zinc-500">
                            {STATUS_ICON.skipped} {t} <span className="text-xs">(non eseguito)</span>
                          </p>
                        ))}
                        {!dry.steps.length && <p className="text-xs text-zinc-500">Questa procedura non ha passi di sola lettura all'inizio: la prova controlla solo i dati e le condizioni.</p>}
                      </>
                    )}
                  </section>
                )}
                <div className="flex gap-2">
                  {!multi && (
                    <button className="btn flex-1 justify-center" onClick={() => void dryRun()} disabled={preparing || dryBusy || !!blocked || !single} title="Controlla dati e condizioni ed esegue solo i passi di sola lettura (per esempio la prova a vuoto di SinLog): sul server non cambia nulla">
                      {dryBusy ? <Loader2 className="size-4 animate-spin" /> : <FlaskConical className="size-4" />} Prova senza scrivere
                    </button>
                  )}
                  <button className="btn btn-primary flex-1 justify-center" onClick={() => void start()} disabled={preparing || !!blocked || !picked.size}>
                    <Play className="size-4" /> Esegui{multi && picked.size > 1 ? ` su ${picked.size} server` : ""}
                  </button>
                </div>
              </>
            )}
          </>
        )}
        {runs?.map((r) => (
          <section key={r.serverId} className="rounded-lg border border-zinc-200 dark:border-zinc-800">
            <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
              <span className="flex-1 truncate font-medium">{r.name}</span>
              {r.production && <span className="rounded bg-red-600 px-1 text-[10px] font-bold text-white">PROD</span>}
              {r.status && r.status !== "running" && <span className={`text-xs ${r.status === "ok" ? "text-emerald-600" : "text-red-600"}`}>{RUN_LABEL[r.status] ?? r.status}</span>}
            </div>
            {r.why && r.steps.every((s) => s.status === "pending") && <p className="px-3 py-2 text-sm whitespace-pre-wrap text-red-700 select-text dark:text-red-400">{r.why}</p>}
            <ul className="divide-y divide-zinc-100 dark:divide-zinc-800">
              {r.steps.map((s, i) => {
                const key = `${r.serverId}:${i}`;
                const st = proc.steps[i];
                return (
                  <li key={i} className="px-3 py-1.5 text-sm">
                    <button className="flex w-full items-center gap-2 text-left" onClick={() => setOpen(open === key ? null : key)} disabled={!s.command && !s.output}>
                      {STATUS_ICON[s.status]}
                      <span className="flex-1 truncate">{st?.title || st?.command || "Conferma"}</span>
                      {st?.always && <span className="text-xs text-zinc-500" title="Gira anche dopo un errore, una conferma annullata o Ferma">sempre</span>}
                      {s.elapsedMs > 0 && <span className="text-xs text-zinc-500 tabular-nums">{(s.elapsedMs / 1000).toFixed(1)} s</span>}
                    </button>
                    {s.why && <p className="ml-5.5 text-xs whitespace-pre-wrap text-red-600 select-text">{s.why}</p>}
                    {s.status === "failed" && s.exitCode != null && !s.why?.includes(`uscita ${s.exitCode}`) && <p className="ml-5.5 text-xs text-red-600">codice di uscita {s.exitCode}</p>}
                    {open === key && (s.command || s.output) && (
                      <pre className="mt-1 max-h-72 overflow-auto rounded bg-zinc-100 p-2 text-xs whitespace-pre-wrap select-text dark:bg-zinc-900">{`${s.command ? `$ ${s.command}\n` : ""}${s.output}`.trim()}</pre>
                    )}
                  </li>
                );
              })}
            </ul>
            {r.status && r.status !== "running" && (
              <div className="flex flex-wrap gap-2 border-t border-zinc-200 px-3 py-2 dark:border-zinc-800">
                {r.report && (
                  <button className="btn text-xs" onClick={() => void navigator.clipboard.writeText(r.report)}>
                    <ClipboardCopy className="size-3.5" /> Copia il rapporto
                  </button>
                )}
                {r.resumeFrom != null && r.runId && !running && (
                  <button className="btn text-xs" onClick={() => void resume(r)}>
                    <RotateCcw className="size-3.5" /> Riprendi dal passo {r.resumeFrom + 1}
                  </button>
                )}
                {r.status === "failed" && !running && (
                  <>
                    <button className="btn text-xs" onClick={() => analyze(r)} disabled={!!aiBlock} title={aiBlock ?? "L'Assistente legge il rapporto e l'output del passo fallito e dice la causa e cosa fare (non esegue nulla)"}>
                      <Sparkles className="size-3.5" /> Analizza l'errore
                    </button>
                    {!multi && (
                      <button className="btn text-xs" onClick={() => void investigate(r)} disabled={!claudeAvail || investigating === r.serverId} title={claudeAvail ? "Claude Code del Mac indaga sul server con gli strumenti di Skipper: legge log e file, i comandi che scrivono li approvi tu" : "Claude Code non è installato su questo Mac"}>
                        {investigating === r.serverId ? <Loader2 className="size-3.5 animate-spin" /> : <SearchCode className="size-3.5" />} Indaga con Claude Code del Mac (agente)
                      </button>
                    )}
                  </>
                )}
              </div>
            )}
            {r.message && (
              <div className="m-3 rounded-lg border border-emerald-300 bg-emerald-50 p-3 dark:border-emerald-800 dark:bg-emerald-950/40">
                <div className="mb-1 flex items-center gap-2">
                  <Mail className="size-4 text-emerald-700" />
                  <span className="flex-1 font-semibold">{r.message.title}</span>
                </div>
                {r.message.to && <p className="text-xs text-zinc-600 dark:text-zinc-400">A: {r.message.to}</p>}
                {r.message.subject && <p className="text-xs text-zinc-600 dark:text-zinc-400">Oggetto: {r.message.subject}</p>}
                <pre className="mt-2 rounded bg-white p-2 text-sm whitespace-pre-wrap select-text dark:bg-zinc-900">{r.message.body}</pre>
                <div className="mt-2 flex flex-wrap gap-2">
                  <button className="btn text-xs" onClick={() => void navigator.clipboard.writeText(r.message!.body)}>
                    <ClipboardCopy className="size-3.5" /> Copia il testo
                  </button>
                  <button className="btn text-xs" onClick={() => mail(r.message!)}>
                    <Mail className="size-3.5" /> Apri in Mail
                  </button>
                </div>
                <p className="mt-2 text-xs text-zinc-500">Il testo contiene la password: Skipper non lo salva, copialo ora.</p>
              </div>
            )}
          </section>
        ))}
        {runs && (
          <div className="flex gap-2">
            {running ? (
              <button className="btn btn-danger" onClick={() => jobRef.current && void procApi.cancel(jobRef.current)}>
                <Square className="size-3.5" /> Ferma
              </button>
            ) : (
              <>
                {!multi && runs.some((r) => r.status === "failed" || r.status === "interrupted") && (
                  <button className="btn btn-primary" onClick={() => void (async () => (!hasMessage || (await confirmDropMessage())) && (await start()))()} title="Esegue di nuovo la procedura dall'inizio, con gli stessi dati">
                    <RotateCcw className="size-3.5" /> Riprova
                  </button>
                )}
                <button className="btn" onClick={() => void (async () => (!hasMessage || (await confirmDropMessage())) && (setRuns(null), setError(null)))()}>
                  <Play className="size-3.5" /> Nuova esecuzione
                </button>
              </>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
