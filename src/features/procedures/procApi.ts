/** Procedure: types and calls of the backend (src-tauri/src/procedures). */
import { Channel, invoke } from "@tauri-apps/api/core";

export type Source = "repo" | "draft";

export interface ProcedureInfo {
  id: string;
  source: Source;
  /** Folder inside the procedures folder (`a/b`, "" = at the top). */
  folder: string;
  title: string;
  description: string;
  version: string;
  tags: string[];
  steps: number;
  multiServer: boolean;
  error: string | null;
  changed: boolean;
}

export type ParamType = "string" | "text" | "email" | "bool" | "enum" | "multi" | "password";
export type StepKind = "command" | "sudo" | "artisan" | "confirm" | "api" | "env";

/** Fields as in the TOML file (snake_case). */
export interface Param {
  name: string;
  label?: string;
  type?: ParamType;
  required?: boolean;
  default?: string;
  suggest?: string;
  help?: string;
  options?: string[];
  source?: string;
  sub_source?: string;
  max?: number;
  pattern?: string;
  generate?: { length: number; symbols?: boolean };
  choice_value?: string;
  choice_label?: string;
}

export interface Step {
  id?: string;
  title?: string;
  kind?: StepKind;
  command?: string;
  method?: string;
  path?: string;
  body?: unknown;
  note?: string;
  stdin?: string;
  capture?: "none" | "text" | "json";
  stop_on_fail?: boolean;
  timeout_secs?: number;
  read_only?: boolean;
  /** Runs even after a failed step, a cancelled confirmation or «Ferma» (format 3). */
  always?: boolean;
}

export interface Procedure {
  format: number;
  id: string;
  version?: string;
  title: string;
  description?: string;
  tags?: string[];
  production?: "confirm" | "forbid" | "allow";
  requires_app?: boolean;
  params?: Param[];
  sources?: { id: string; title?: string; kind?: StepKind; command?: string; path?: string }[];
  preconditions?: { title: string; value: string; message?: string }[];
  steps: Step[];
  message?: { title?: string; to?: string; subject?: string; body: string };
  api?: { base?: string; token?: string };
}

export interface ProcedureText {
  text: string;
  procedure: Procedure | null;
  error: string | null;
}

export interface RepoSettings {
  url: string;
  branch: string;
  subdir: string;
  dir: string | null;
}

export interface RepoStatus {
  cloned: boolean;
  dir: string;
  folder: string;
  sha: string | null;
  branch: string | null;
  changed: string[];
  ahead: number;
  error: string | null;
  needsTerminal: boolean;
  command: string | null;
}

export interface CheckResult {
  title: string;
  ok: boolean;
  value: string;
  message: string | null;
}

export interface Prepared {
  values: Record<string, unknown>;
  /** Choices of the enum/multi params computed by the backend (choice_value/choice_label). */
  choices?: Record<string, Choice[]>;
  checks: CheckResult[];
  error: string | null;
  production: boolean;
  appPath: string | null;
}

export type StepStatus = "pending" | "running" | "ok" | "confirmed" | "failed" | "skipped";

export interface RenderedMessage {
  title: string;
  to: string;
  subject: string;
  body: string;
}

export type RunEvent =
  | { event: "serverStart"; serverId: string; serverName: string; runId: string; production: boolean }
  | { event: "stepStart"; serverId: string; step: number; command: string }
  | { event: "output"; serverId: string; step: number; text: string }
  | { event: "stepEnd"; serverId: string; step: number; status: StepStatus; why: string | null; elapsedMs: number; exitCode: number | null }
  | { event: "waiting"; serverId: string; step: number; kind: "confirm" | "sudo"; text: string; wrong: boolean }
  | { event: "serverEnd"; serverId: string; runId: string; status: string; why: string | null; report: string; message: RenderedMessage | null; resumeFrom: number | null }
  | { event: "finished"; status: string };

export interface StepRec {
  title: string;
  status: StepStatus | null;
  why: string | null;
  elapsedMs: number;
  exitCode: number | null;
  command: string;
  output: string;
}

export interface RunRow {
  id: string;
  procedureId: string;
  procedureVersion: string;
  title: string;
  repoSha: string | null;
  dirty: boolean;
  serverId: string;
  serverName: string;
  production: boolean;
  startedAt: string;
  endedAt: string | null;
  status: string;
  data: { params?: { label: string; value: string }[]; steps?: StepRec[]; why?: string | null; report?: string; source?: string };
}

/** One item of a list read by a source: strings, or objects with value (or code) and label. */
export interface Choice {
  value: string;
  label: string;
  /** Takes sub-choices (sections). */
  sub: boolean;
}

export function choices(values: Record<string, unknown>, path: string | undefined): Choice[] {
  if (!path) return [];
  let v: unknown = values;
  for (const seg of path.split(".")) v = v && typeof v === "object" ? (v as Record<string, unknown>)[seg] : undefined;
  if (!Array.isArray(v)) return [];
  return v.map((x) => {
    if (x && typeof x === "object") {
      const o = x as Record<string, unknown>;
      const value = String(o.value ?? o.code ?? "");
      return { value, label: String(o.label ?? value), sub: o.sections === true || o.sub === true };
    }
    return { value: String(x), label: String(x), sub: false };
  });
}

/** `{{a|first|ascii|lower}}.{{b|lower}}`: the filters a `suggest` may use, on the dialog's values. */
export function suggest(tpl: string, values: Record<string, unknown>): string {
  const fold = (s: string) =>
    s
      .normalize("NFD")
      .replace(/[̀-ͯ]/g, "")
      .replace(/[^A-Za-z0-9._-]/g, "");
  return tpl.replace(/\{\{([^}]*)\}\}/g, (_, inner: string) => {
    const [path, ...filters] = inner.split("|").map((s) => s.trim());
    let v = String(values[path] ?? "");
    for (const f of filters) {
      if (f === "lower") v = v.toLowerCase();
      else if (f === "upper") v = v.toUpperCase();
      else if (f === "trim") v = v.trim();
      else if (f === "first") v = v.trim().charAt(0);
      else if (f === "nospace") v = v.replace(/\s+/g, "");
      else if (f === "ascii") v = fold(v);
    }
    return v;
  });
}

/** A batch of Claude Code waiting for the approval (src-tauri/src/procedures/agent.rs). */
export interface BatchItem {
  procedureId: string;
  title: string;
  source: Source;
  dirty: boolean;
  key: string;
  steps: string[];
  values: [string, string][];
  check: { title: string; ok: boolean; why: string | null }[];
}

export interface Batch {
  id: string;
  session: string;
  serverId: string;
  serverName: string;
  production: boolean;
  note: string;
  created: string;
  items: BatchItem[];
}

export interface BatchMessage {
  key: string;
  batch: string;
  serverName: string;
  item: string;
  message: RenderedMessage;
}

export type BatchEvent =
  | { type: "pending"; batch: Batch }
  | { type: "gone"; id: string }
  | { type: "run"; id: string; index: number; event: RunEvent }
  | { type: "done"; id: string; status: string };

export const BATCH_EVENT = "procedure-batch";

export const procApi = {
  agentLaunch: (serverId: string, source: Source, id: string, request: string, files: string[]) =>
    invoke<{ id: string; command: string; remotePort: number; firstMessage: string | null }>("procedure_agent_launch", { serverId, source, id, request, files }),
  batches: () => invoke<Batch[]>("procedure_batches"),
  /** `message`: «Rispondi…», a question or a remark (with approve false: not a refusal). */
  decide: (id: string, approve: boolean, note = "", message = "") => invoke<boolean>("procedure_batch_decide", { id, decision: { approve, note, message } }),
  dryRun: (serverId: string, source: Source, id: string, values: Record<string, unknown>, app?: string | null) =>
    invoke<{ steps: { title: string; ok: boolean; why: string | null }[]; notRun: string[] }>("procedure_dry_run", { serverId, source, id, values, app: app ?? null }),
  batchMessages: () => invoke<BatchMessage[]>("procedure_batch_messages"),
  batchMessageDone: (key: string) => invoke<void>("procedure_batch_message_done", { key }),
  settings: () => invoke<{ settings: RepoSettings; dir: string }>("procedure_settings_get"),
  saveSettings: (settings: RepoSettings) => invoke<void>("procedure_settings_save", { settings }),
  status: () => invoke<RepoStatus>("procedure_repo_status"),
  sync: () => invoke<RepoStatus>("procedure_repo_sync"),
  list: () => invoke<ProcedureInfo[]>("procedure_list"),
  get: (source: Source, id: string) => invoke<ProcedureText>("procedure_get", { source, id }),
  validate: (text: string) => invoke<ProcedureText>("procedure_validate", { text }),
  write: (source: Source, replaces: string | null, text: string, folder?: string) => invoke<ProcedureInfo>("procedure_write", { source, replaces, text, folder: folder ?? null }),
  move: (id: string, folder: string) => invoke<string>("procedure_move", { id, folder }),
  remove: (source: Source, id: string) => invoke<void>("procedure_delete", { source, id }),
  publishDraft: (id: string, folder?: string) => invoke<ProcedureInfo>("procedure_publish_draft", { id, folder: folder ?? null }),
  /** `app`: the Laravel app of `{app}` when the server has more than one (default: the server's). */
  prepare: (serverId: string, source: Source, id: string, app?: string | null) => invoke<Prepared>("procedure_prepare", { serverId, source, id, app: app ?? null }),
  preview: (serverId: string, source: Source, id: string, values: Record<string, unknown>, app?: string | null) => invoke<string[]>("procedure_preview", { serverId, source, id, values, app: app ?? null }),
  runs: (procedureId: string | null, serverId: string | null, limit = 100) => invoke<RunRow[]>("procedure_runs", { procedureId, serverId, limit }),
  answer: (jobId: string, answer: { ok: boolean; password?: string; remember?: boolean }) => invoke<boolean>("procedure_answer", { jobId, answer }),
  migrate: () => invoke<number>("procedure_migrate_runbooks"),
  /** «Salva come procedura» (Comandi su più server): a one-step draft; its id. */
  draftFromCommand: (title: string, command: string, timeoutSecs: number) => invoke<string>("procedure_draft_from_command", { title, command, timeoutSecs }),
  cancel: (jobId: string) => invoke<boolean>("job_cancel", { jobId }),
  start(serverIds: string[], source: Source, id: string, values: Record<string, unknown>, ntfy: boolean, onEvent: (e: RunEvent) => void, app?: string | null) {
    const jobId = crypto.randomUUID();
    const channel = new Channel<RunEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("procedure_run_start", { serverIds, source, id, values, ntfy, jobId, channel, appPath: app ?? null }).then(() => jobId);
  },
  resume(runId: string, fromStep: number, onEvent: (e: RunEvent) => void) {
    const jobId = crypto.randomUUID();
    const channel = new Channel<RunEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("procedure_run_resume", { runId, fromStep, jobId, channel }).then(() => jobId);
  },
};

/** Opens Procedure from anywhere (a server's home): the shell switches tool, the view picks the server. */
export const PROCEDURES_EVENT = "connector:procedures";
export function openProcedures(serverId?: string) {
  window.dispatchEvent(new CustomEvent(PROCEDURES_EVENT, { detail: { serverId } }));
}

let pendingOpen: { source: Source; id: string } | null = null;
/** Opens Procedure on a procedure, in «Modifica» (a draft just created elsewhere). */
export function openProcedure(open: { source: Source; id: string }) {
  pendingOpen = open;
  window.dispatchEvent(new CustomEvent(PROCEDURES_EVENT, { detail: {} }));
}
/** The procedure waiting for the view (once). */
export function takePendingProcedure() {
  const p = pendingOpen;
  pendingOpen = null;
  return p;
}
