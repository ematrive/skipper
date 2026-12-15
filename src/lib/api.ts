import { Channel, invoke } from "@tauri-apps/api/core";
import type { TunnelDef } from "./tunnels";
import { confirmDialog } from "./dialog";

export type DbKind = "mysql" | "postgres" | "sqlite" | "redis" | "mssql" | "oracle" | "sftp" | "s3" | "mqtt" | "influx" | "rdp" | "vnc" | "nodered";

export type SshAuth = { type: "agent" } | { type: "key"; path: string } | { type: "password" };

export interface SshConfig {
  host: string;
  port: number;
  user: string;
  auth: SshAuth;
}

export interface ConnectionConfig {
  id: string;
  /** Server of this resource. As listed, the connection is flattened: ssh, group, color,
   *  production and share come from the server. For a server's pseudo-connection = id. */
  serverId: string;
  /** Name of the server (filled by the backend when listing). */
  serverName?: string;
  name: string;
  kind: DbKind;
  group: string;
  color: string | null;
  production: boolean;
  tags: string[];
  host: string;
  port: number;
  username: string;
  database: string | null;
  sqlitePath: string | null;
  redisDb: number | null;
  ssh: SshConfig | null;
  /** MySQL / Postgres without SSH to another computer: true encrypts without checking the server's certificate, false checks it; absent (saved before 1.47): not checked. */
  tlsInsecure?: boolean | null;
  notes: string;
  /** Laravel app directory on the server (log files). */
  appPath?: string | null;
  /** SFTP: folder the file browser starts in (empty = home, "~/" allowed). */
  startPath?: string | null;
  /** S3: endpoint, region, bucket (access key = username, secret = DB password). */
  s3?: S3Options | null;
  /** MQTT: protocol, client id, TLS, last will (user = username, password = DB password). */
  mqtt?: MqttOptions | null;
  /** InfluxDB 2.x: organization and TLS (the API token = DB password). */
  influx?: InfluxOptions | null;
  /** Node-RED: port of this computer for the editor, https, admin path (user = username, password = DB password, only with adminAuth). */
  nodered?: NodeRedOptions | null;
  /** What agents may see of the resource (null = offered, automatic masking). */
  agent?: AgentOptions | null;
  /** «Sola lettura»: the backend refuses every change (replicas). */
  readOnly?: boolean;
  /** Shared with the team (null = private). The backend fills the fields. */
  share?: ShareInfo | null;
}

/** A server (SSH host, or this computer when ssh is null) with its resources. */
/** A Laravel app of a server besides its default one. */
export interface LaravelAppDef {
  name: string;
  path: string;
}

export interface ServerConfig {
  id: string;
  name: string;
  /** Customer. */
  group: string;
  color: string | null;
  production: boolean;
  tags: string[];
  notes: string;
  ssh: SshConfig | null;
  /** Default Laravel app directory (resources may override it). */
  appPath?: string | null;
  /** Other Laravel apps on the same server (the default one is `appPath`). Shared with the team. */
  apps?: LaravelAppDef[];
  /** Folder «File» starts in (empty = app path, then home). */
  startPath?: string | null;
  /** Resource opened by a double click in the sidebar. */
  defaultResource?: string | null;
  /** Agents on the server (OpenCode, Codex) may read its resources through Skipper (MCP). */
  agents?: boolean;
  /** «Modalità brave»: Claude Code on this Mac runs commands on the server, with passwordless sudo on demand. Never shared. */
  brave?: boolean;
  /** This Mac's ssh-agent forwarded to the server (terminal, Git panel). Never shared. */
  forwardAgent?: boolean;
  /** Unix user the agents run as (sudo -u) instead of the SSH user. */
  agentUser?: string | null;
  /** ntfy topics where the monitor alerts of this server are published (shared with the team). */
  ntfyTopics?: string[];
  /** NetBird peer (name, DNS label or IP) when the SSH host doesn't identify it. */
  netbirdPeer?: string | null;
  /** Devices of the customer's network reached through the server («Tunnel» tool, shared with the team). */
  tunnels?: TunnelDef[];
  /** E-mail domains of the customer: helpdesk requests from them are about this server (shared with the team). */
  mailDomains?: string[];
  share?: ShareInfo | null;
}

export function emptyServer(group = ""): ServerConfig {
  return {
    id: "",
    name: "",
    group,
    color: null,
    production: false,
    tags: [],
    notes: "",
    ssh: { host: "", port: 22, user: "", auth: { type: "agent" } },
    appPath: null,
    startPath: null,
    defaultResource: null,
    share: null,
  };
}

/** The server as a connection (SFTP kind), like the backend: what File / Terminale / Host use. */
export function serverConn(s: ServerConfig): ConnectionConfig {
  return {
    id: s.id,
    serverId: s.id,
    serverName: s.name,
    name: s.name,
    kind: "sftp",
    group: s.group,
    color: s.color,
    production: s.production,
    tags: s.tags,
    host: "",
    port: 0,
    username: "",
    database: null,
    sqlitePath: null,
    redisDb: null,
    ssh: s.ssh,
    notes: s.notes,
    appPath: s.appPath ?? null,
    startPath: s.startPath?.trim() ? s.startPath : (s.appPath ?? null),
    s3: null,
    share: s.share ?? null,
  };
}

/** "Acme prod / " before a resource name in lists across servers (the workspace for a server itself). */
export function serverPrefix(c: Pick<ConnectionConfig, "serverName" | "name" | "group">): string {
  const p = c.serverName && c.serverName !== c.name ? c.serverName : c.group;
  return p && p !== c.name ? `${p} / ` : "";
}
/** Text filter of the cross-server lists: name, server, workspace and tags. */
export function matchConn(c: ConnectionConfig, q: string): boolean {
  const n = q.trim().toLowerCase();
  return !n || [c.name, c.serverName ?? "", c.group, ...c.tags].some((s) => s.toLowerCase().includes(n));
}
export const connLabel = (c: Pick<ConnectionConfig, "serverName" | "name" | "group">) => serverPrefix(c) + c.name;

/** A resource with its server's fields (as the backend lists it). */
export function flatten(r: ConnectionConfig, s: ServerConfig): ConnectionConfig {
  return { ...r, serverId: s.id, serverName: s.name, group: s.group, color: s.color, production: s.production, ssh: s.ssh, share: s.share ?? null, appPath: r.appPath?.trim() ? r.appPath : (s.appPath ?? null) };
}

export interface InfluxOptions {
  /** Empty = the only organization the token sees. */
  org: string;
  https: boolean;
  tlsInsecure: boolean;
}

export const emptyInflux = (): InfluxOptions => ({ org: "", https: false, tlsInsecure: false });

export interface NodeRedOptions {
  /** Port of this computer the editor is served on (fixed: the page keeps its login); 0 = chosen when saving. */
  localPort: number;
  https: boolean;
  /** httpAdminRoot when it is not / (e.g. /admin). */
  path: string;
  /** The service running Node-RED on the server (log, restart); absent = found when the editor opens. */
  service?: NodeRedService | null;
  /** «Node-RED di prova»: the agents' changes and injects go without approval (not in production). */
  sandbox?: boolean;
}
export interface NodeRedService {
  kind: "systemd" | "docker";
  name: string;
}

export const emptyNodeRed = (): NodeRedOptions => ({ localPort: 0, https: false, path: "" });

// ---------- InfluxDB ----------

export interface InfluxBucket {
  name: string;
  /** _monitoring, _tasks. */
  system: boolean;
  /** 0 = forever. */
  retentionSecs: number;
}

/** A Flux table of the result: rows start..end, grouped by key (field, measurement, tags). */
export interface InfluxSeries {
  key: [string, string][];
  start: number;
  end: number;
  /** Column of _value (null after a pivot or a custom projection). */
  valueCol: number | null;
  numeric: boolean;
}

export interface InfluxResult {
  /** Union of the columns of every table; typeName = Flux datatype (double, dateTime:RFC3339…). */
  columns: ColumnMeta[];
  rows: Cell[][];
  series: InfluxSeries[];
  truncated: boolean;
  elapsedMs: number;
}

export interface InfluxSchemaRequest {
  what: "measurements" | "fields" | "tags" | "tagValues";
  bucket: string;
  measurement?: string | null;
  tag?: string | null;
  /** Flux duration, e.g. -30d. */
  start?: string;
  /** Tag filters already chosen: narrow the values of the other tags. */
  filters?: [string, string[]][];
}

export interface AgentOptions {
  enabled: boolean;
  maskAuto: boolean;
  /** `column` or `table.column`. */
  maskColumns: string[];
}
export const defaultAgent = (): AgentOptions => ({ enabled: true, maskAuto: true, maskColumns: [] });
/** Whether agents (MCP) may read this resource (files and S3 never). */
export const agentsAllowed = (c: Pick<ConnectionConfig, "agent">) => c.agent?.enabled ?? true;

export interface DetectedAgent {
  agent: "opencode" | "codex" | "claude";
  version: string | null;
  /** Latest release (npm registry); null offline. */
  latest: string | null;
  outdated: boolean;
  /** Official commands to install / update it on the server. */
  install: string;
  update: string;
}
/** Event: resources disconnected from outside their workspace (detail: their ids). */
export const RESOURCES_CLOSED = "connector:resources-closed";
/** Display names of the agents. */
export const AGENT_NAMES: Record<string, string> = { opencode: "OpenCode", codex: "Codex", claude: "Claude Code", "Assistente (chat)": "L'Assistente", "Claude Code esterno": "Claude Code (accesso esterno)" };
export interface AgentCall {
  at: string;
  tool: string;
  resource: string | null;
  detail: string;
  rows: number | null;
  ms: number;
  error: string | null;
}
export interface AgentInfo {
  id: string;
  serverId: string;
  agent: string;
  started: string;
  remotePort: number;
  calls: AgentCall[];
  /** MCP client (name and version) once the agent reached Skipper. */
  client: string | null;
  /** App folder (canonical) and its kind, when configured on the server. */
  app: string | null;
  project: string | null;
  git: boolean;
  /** Files written by Skipper after an approval. */
  applied: number;
  /** Brave mode: Claude Code on this Mac, commands on the server through Skipper. */
  local: boolean;
  /** Shell commands approved automatically until then. */
  autoUntil: string | null;
}
/** A file of the app changed during an agent session. */
export interface AgentFileChange {
  path: string;
  rel: string;
  /** connector: written after an approval; outside: changed some other way (shell…). */
  origin: "connector" | "outside";
  /** Did not exist when the session started (or not in the last commit). */
  isNew: boolean;
  /** The text before; null when new or not text. */
  before: string | null;
  after: string | null;
  note: string | null;
  revertable: boolean;
}
export interface ProposalItem {
  text: string;
  count: number | null;
  /** SQL: { columns, rows, truncated }; Redis: the key's detail; file: { old, new, isNew, abs }. */
  before: { columns?: string[]; rows?: (string | null)[][]; truncated?: boolean; kind?: string; ttlMs?: number; length?: number; [k: string]: unknown } | null;
  note: string | null;
}
export interface AgentProposal {
  id: string;
  session: string;
  serverId: string;
  serverName: string;
  production: boolean;
  agent: string;
  resource: string;
  resourceId: string;
  dbKind: DbKind | null;
  /** serial: bytes Claude Code proposes for a serial port (mcp/serial_tools.rs): item text = shown text, note = hex, count = bytes. */
  /** prodguard: a Bash command of Claude Code on the Mac towards a production server (mcp/prodguard.rs). */
  /** nodered: changes to Node-RED flows (mcp/nodered.rs): one item per flow, before = { added, removed, changed: [{ label, fields: [name, before, after][] }] }. */
  /** tunnel / resource: new tunnels or a new resource of a server proposed by Claude Code (mcp/setup.rs): one item per tunnel, before = the tunnel or the resource's fields. */
  kind: "sql" | "redis" | "file" | "api" | "shell" | "access" | "mcp" | "secret" | "confirm" | "prodguard" | "serial" | "nodered" | "nodered_action" | "tunnel" | "resource";
  reason: string;
  schema: string | null;
  db: number | null;
  items: ProposalItem[];
  created: string;
}
export type AgentEvent =
  | { type: "proposal"; proposal: AgentProposal }
  | { type: "proposalClosed"; id: string }
  | { type: "call"; session: string; call: AgentCall }
  | { type: "ended"; session: string; reason: string }
  | { type: "connected"; session: string; client: string }
  | { type: "applyFailed"; session: string; agent: string; what: string; message: string }
  | { type: "appliedFree"; session: string; agent: string; resource: string; what: string }
  | { type: "brave"; status: BraveStatus }
  | { type: "autoApprove"; session: string; minutes: number }
  | { type: "assistant"; chat: string; action: Record<string, unknown> }
  /** An agent wrote in an investigation (note, closing, resumed). */
  | { type: "investigation"; id: string };

/** Passwordless sudo of a server (brave mode). */
export type BraveScope = "all" | "services";

export interface BraveSettings {
  defaultMinutes: number;
  maxTotalMinutes: number;
  maxAutoMinutes: number;
  touchId: boolean;
  extraDangerous: string[];
  extraRead: string[];
  services: string[];
}

export interface BraveReport {
  serverId: string;
  serverName: string;
  from: string | null;
  to: string | null;
  /** Written by the agent with intervention_summary. */
  summary: string | null;
  /** Markdown without title and summary. */
  body: string;
  commands: number;
}

export interface BraveStatus {
  serverId: string;
  serverName: string | null;
  active: boolean;
  since: string | null;
  until: string | null;
  reason: string | null;
  by: string | null;
  /** How the server removes the rule: systemd | at | sleep. */
  timer: string | null;
  /** «tutto» or «solo servizi» (then `commands` lists what sudo allows). */
  scope: BraveScope;
  commands: string[];
  /** The SSH user already had passwordless sudo through other rules. */
  preexisting: boolean;
  note: string | null;
}

export interface Investigation {
  id: string;
  serverId: string;
  serverName: string;
  created: string;
  title: string;
  text: string;
  mask: boolean;
  sentText: string;
  guide: string;
  status: "aperta" | "chiusa";
  outcome: string;
  /** Draft reply to the customer (the agent's at the closing, or regenerated here). */
  reply: string;
  /** How formal the reply is ("" = not chosen: lei). */
  tone: ReplyTone | "";
  images: { name: string; mime: string; size: number }[];
  events: { at: string; text: string }[];
  /** The Gmail thread it came from («Da Gmail…»). */
  gmailThread?: string;
  /** Who opened it: the name in the team (empty without a team). */
  by: string;
  /** Last change of title, report, guide, status or outcome. */
  updatedAt: string;
  /** In the team archive at least once (shared server). */
  published: boolean;
  /** Opened by a colleague: the original text is not on this Mac. */
  remote: boolean;
  /** The helpdesk request it started from. */
  request?: string;
  /** The Laravel app it is about (folder; empty = the server's default one). */
  app?: string;
}
export type ReplyTone = "lei" | "tu" | "voi";
export interface InvestigationInput {
  id?: string | null;
  serverId: string;
  title: string;
  text: string;
  mask: boolean;
  sentText: string;
  guide: string;
  status?: string | null;
  outcome?: string | null;
  reply?: string | null;
  tone?: ReplyTone | null;
  /** Omitted: keep the saved screenshots. */
  images?: { name: string; mime: string; data: string }[] | null;
  /** Omitted: keep the linked Gmail thread. */
  gmailThread?: string | null;
  /** The helpdesk request it starts from. */
  request?: string | null;
  /** The Laravel app ("" = the default one; omitted: keep the chosen one). */
  app?: string | null;
}
/** Offers a resource to the agents, or excludes it (e.g. a supplier's database read only by people). */
export const setAgentsAllowed = (c: ConnectionConfig, enabled: boolean) => api.saveConnection({ ...c, agent: { ...(c.agent ?? defaultAgent()), enabled } }, {});

export interface GoogleStatus {
  /** An OAuth client is available (built into Skipper or entered in Impostazioni). */
  configured: boolean;
  ownClient: boolean;
  builtin: boolean;
  /** Address of the connected account. */
  email: string | null;
  /** The account also gave access to the calendars (accounts connected for Gmail only: reconnect). */
  calendar: boolean;
}
export interface CalendarInfo {
  id: string;
  name: string;
  primary: boolean;
  writable: boolean;
}
export interface CalendarSettings {
  /** Shared calendar of the maintenance windows. */
  maintenanceCal: string | null;
  /** Calendar of the interventions with passwordless sudo. */
  interventionsCal: string | null;
  interventionsAuto: boolean;
  /** Calendars in the Home (empty = primary). */
  homeCals: string[];
}
export interface TodayEvent {
  id: string;
  title: string;
  start: string;
  end: string;
  allDay: boolean;
  meet: string | null;
  link: string | null;
}
export interface GmailThreadSummary {
  id: string;
  subject: string;
  from: string;
  date: string;
  snippet: string;
  messages: number;
}
export interface GmailThread {
  id: string;
  subject: string;
  text: string;
  senders: string[];
  images: MailImage[];
  skipped: string[];
  link: string;
  /** The same messages one by one (for `googleApi.clean`). */
  messages: { from: string; when: string; body: string }[];
  /** `text` before the fixed rules (legal notices…): «Ripristina la mail originale». */
  original: string;
  /** Message-ID of each message (without `<>`): to find its helpdesk request. */
  messageIds: string[];
}
export interface MailImage {
  name: string;
  mime: string;
  dataUrl: string;
  width?: number | null;
  height?: number | null;
  message?: number;
  inline?: boolean;
  repeated?: boolean;
  /** Left out by the rules (logo, icon, the same image in every message): why. */
  discarded?: string | null;
}
/** Claude's cleaning of a mail: the text without signatures (null: not asked) and, per image, why to leave it out. */
export interface MailCleaned {
  text: string | null;
  discard: (string | null)[];
  signatures: number;
}
export interface MailCleanSettings {
  enabled: boolean;
  model: string;
}
/** A mail to helpdesk@ classified by Claude (see `helpdesk.rs`). */
export interface HelpRequest {
  id: string;
  messageId: string;
  received: string;
  from: string;
  fromDomain: string;
  subject: string;
  title: string;
  summary: string;
  text: string;
  support: boolean;
  serverId: string | null;
  serverName: string;
  confidence: string;
  alternatives: string[];
  urgent: boolean;
  messages: number;
  lastAt: string;
  status: "attesa" | "presa" | "scartata" | "risolta" | "unita";
  /** Message-IDs of the customer's replies (and of the mails joined in). */
  followups: string[];
  /** Solved, and the customer replied only to thank or confirm: Claude's one line on it (it stays solved). */
  closingReply?: string;
  /** First Message-IDs of its other conversations (joined with «Unisci a…»). */
  roots?: string[];
  /** `unita`: the request it was joined to. */
  mergedInto: string;
  classifiedBy: string;
  takenBy: string;
  takenAt: string;
  investigation: string | null;
  dismissedBy: string;
  updatedAt: string;
  dirty: boolean;
}
export interface HelpdeskSettings {
  enabled: boolean;
  address: string;
  model: string;
}
export interface HelpdeskChanges {
  new: HelpRequest[];
  taken: HelpRequest[];
}
export const helpdeskApi = {
  settings: () => invoke<HelpdeskSettings>("helpdesk_settings"),
  saveSettings: (settings: HelpdeskSettings) => invoke<void>("helpdesk_save_settings", { settings }),
  list: () => invoke<HelpRequest[]>("helpdesk_list"),
  /** The requests and, with `old`, the history of the last year (read from the team's archive). */
  history: (old: boolean) => invoke<HelpRequest[]>("helpdesk_history", { old }),
  check: () => invoke<void>("helpdesk_check"),
  update: (id: string, action: "take" | "release" | "dismiss" | "restore" | "link" | "attach", investigation?: string) => invoke<HelpRequest>("helpdesk_update", { id, action, investigation: investigation ?? null, into: null }),
  /** «Unisci a…»: `id` is the same request as `into` (it takes its mails, `id` leaves the lists). */
  merge: (id: string, into: string) => invoke<HelpRequest>("helpdesk_update", { id, action: "merge", investigation: null, into }),
};

export const googleApi = {
  status: () => invoke<GoogleStatus>("google_status"),
  setClient: (id: string, secret: string) => invoke<GoogleStatus>("google_set_client", { id, secret }),
  connect: () => invoke<GoogleStatus>("google_connect"),
  disconnect: () => invoke<GoogleStatus>("google_disconnect"),
  threads: (query: string) => invoke<GmailThreadSummary[]>("gmail_threads", { query }),
  /** `more`: other conversations of the same request, their messages in by date. */
  thread: (id: string, more?: string[]) => invoke<GmailThread>("gmail_thread", { id, more: more ?? null }),
  clean: (t: GmailThread) => invoke<MailCleaned>("mail_clean", { subject: t.subject, messages: t.messages, images: t.images }),
  cleanSettings: () => invoke<MailCleanSettings>("mail_clean_settings"),
  saveCleanSettings: (settings: MailCleanSettings) => invoke<void>("mail_clean_save_settings", { settings }),
  calendars: () => invoke<CalendarInfo[]>("google_calendars"),
  calendarSettings: () => invoke<CalendarSettings>("calendar_settings"),
  setCalendarSettings: (settings: CalendarSettings) => invoke<CalendarSettings>("calendar_set_settings", { settings }),
  today: () => invoke<TodayEvent[]>("calendar_today"),
};

export const investigationApi = {
  mask: (text: string) => invoke<string>("investigation_mask", { text }),
  defaultGuide: () => invoke<string>("investigation_default_guide"),
  save: (input: InvestigationInput) => invoke<Investigation>("investigation_save", { input }),
  list: (serverId?: string) => invoke<Investigation[]>("investigation_list", { serverId: serverId ?? null }),
  get: (id: string) => invoke<Investigation>("investigation_get", { id }),
  /** A new draft reply to the customer in `tone`, from the report and `outcome` (null: the saved one), rewriting `current`. Not saved. */
  reply: (id: string, tone: ReplyTone, outcome: string | null, current: string) => invoke<string>("investigation_reply", { id, tone, outcome, current }),
  images: (id: string) => invoke<{ name: string; mime: string; dataUrl: string }[]>("investigation_images", { id }),
  remove: (id: string) => invoke<void>("investigation_delete", { id }),
  launch: (id: string, agent: string) => invoke<{ id: string; command: string; remotePort: number; firstMessage: string | null }>("investigation_launch", { id, agent }),
  /** Claude Code on this Mac: the brief reaches it through Skipper's MCP. */
  launchLocal: (id: string) => invoke<{ id: string; command: string; remotePort: number; firstMessage: string | null }>("investigation_launch_local", { id }),
  /** A file dragged from the Finder (by path). */
  readLocal: (path: string) => invoke<{ name: string; mime: string; dataUrl: string }>("investigation_read_local", { path }),
};

/** «Accesso da Claude Code»: Skipper's tools for any Claude Code on this Mac (reads, manual, Notes, handing over to the user). */
export interface McpExternalStatus {
  enabled: boolean;
  port: number;
  listening: boolean;
  error: string | null;
  url: string;
  /** `claude mcp add …` with the token (null while off). */
  command: string | null;
  calls: number;
  servers: number;
  /** Installed as the Claude Code plugin `skipper`: port and token follow by themselves. */
  plugin: boolean;
  /** «Vede cosa hai aperto»: what is in front, the terminals' last lines, the Testi. */
  context: boolean;
  /** «Propone modifiche»: SQL, Redis, files, API that write, each approved in Skipper. */
  propose: boolean;
  /** «Procedure»: Skipper's procedures as a batch approved in Skipper. */
  procedures: boolean;
  /** «Controllo dei comandi di produzione»: ssh/scp/rsync of Claude Code to production wait for approval. */
  prodGuard: boolean;
}
export type McpExternalSettings = { enabled: boolean; port: number; context: boolean; propose: boolean; procedures: boolean; prodGuard: boolean };
export const mcpExternalApi = {
  status: () => invoke<McpExternalStatus>("mcp_external_status"),
  set: (settings: McpExternalSettings) => invoke<McpExternalStatus>("mcp_external_set", { settings }),
  regenerate: () => invoke<McpExternalStatus>("mcp_external_regenerate"),
  register: () => invoke<string>("mcp_external_register"),
};

/** «Server MCP» of the user (Tracker…): in the Assistente's chat and in «Servizi MCP». */
export interface McpServer {
  id: string;
  name: string;
  enabled: boolean;
  kind: "http" | "sse" | "stdio";
  /** URL, or the command for stdio. */
  target: string;
  imported: boolean;
  /** Still has `${VAR}` in it. */
  envVars: boolean;
  /** Has an Authorization header. */
  auth: boolean;
  /** Tools not in `perms`: used freely ("allow") or after a confirmation ("ask"). */
  defaultPerm: "allow" | "ask";
  perms: Record<string, McpPerm>;
}
export type McpPerm = "allow" | "ask" | "deny";
/** A tool's permission on a server. */
export const mcpPerm = (s: McpServer | undefined, tool: string): McpPerm => s?.perms?.[tool] ?? (s?.defaultPerm === "ask" ? "ask" : "allow");
/** A call recorded in «Registro». */
export interface McpCall {
  id: number;
  at: string;
  serverId: string;
  serverName: string;
  tool: string;
  origin: string;
  args: string;
  ok: boolean;
  error: string | null;
  ms: number | null;
  preview: string | null;
}
export interface McpServerInput {
  id?: string;
  name: string;
  enabled: boolean;
  url?: string;
  /** undefined = keep, "" = remove. */
  token?: string;
  /** JSON as in Claude Code: wins over url/token. */
  config?: string;
}
export interface McpImportCandidate {
  key: string;
  name: string;
  kind: string;
  target: string;
  project: string | null;
  exists: boolean;
  envVars: boolean;
  auth: boolean;
  error: string | null;
}
export interface McpTool {
  name: string;
  title?: string;
  description?: string;
  inputSchema?: Record<string, unknown>;
  annotations?: { readOnlyHint?: boolean; destructiveHint?: boolean; title?: string };
}
export interface McpCallOutput {
  isError: boolean;
  text: string;
  structured: unknown;
  ms: number;
}
export const mcpServersApi = {
  list: () => invoke<McpServer[]>("mcp_servers_list"),
  save: (input: McpServerInput) => invoke<McpServer[]>("mcp_server_save", { input }),
  enable: (id: string, enabled: boolean) => invoke<McpServer[]>("mcp_server_enable", { id, enabled }),
  remove: (id: string) => invoke<McpServer[]>("mcp_server_delete", { id }),
  config: (id: string) => invoke<string>("mcp_server_config", { id }),
  importScan: () => invoke<McpImportCandidate[]>("mcp_import_scan"),
  importApply: (keys: string[]) => invoke<McpServer[]>("mcp_import_apply", { keys }),
  tools: (id: string) => invoke<McpTool[]>("mcp_tools", { id }),
  call: (id: string, tool: string, args: Record<string, unknown>, origin = "strumenti") => invoke<McpCallOutput>("mcp_call", { id, tool, args, origin }),
  calls: (serverId: string | null, search: string, before?: number) => invoke<McpCall[]>("mcp_calls_list", { serverId, search, before: before ?? null }),
  clearCalls: (serverId: string | null) => invoke<number>("mcp_calls_clear", { serverId }),
  setPerms: (id: string, defaultPerm: "allow" | "ask", perms: Record<string, McpPerm>) => invoke<McpServer[]>("mcp_server_perms", { id, defaultPerm, perms }),
  setPerm: (id: string, tool: string, perm: McpPerm) => invoke<McpServer[]>("mcp_server_perm", { id, tool, perm }),
  savedList: () => invoke<McpSavedCall[]>("mcp_saved_list"),
  savedSave: (call: McpSavedCall) => invoke<McpSavedCall[]>("mcp_saved_save", { call }),
  savedDelete: (id: string) => invoke<McpSavedCall[]>("mcp_saved_delete", { id }),
  savedReorder: (ids: string[]) => invoke<McpSavedCall[]>("mcp_saved_reorder", { ids }),
  /** A recipe's call to Skipper itself (only worklog_hours): its JSON. */
  skipperCall: (tool: string, args: Record<string, unknown>) => invoke<string>("recipe_skipper_call", { tool, args }),
};
/** A personal dashboard («Dashboard» → its pill), built by the Assistente's chat. */
export interface Board {
  id: string;
  name: string;
  /** Variables chosen at the top of the dashboard, used by the recipes as `{{var.nome}}` and `vars`. */
  vars?: BoardVar[];
}
export interface BoardVar {
  name: string;
  label: string;
  options: { value: string; label?: string }[];
  default: string;
}
export const boardsApi = {
  list: () => invoke<Board[]>("boards_list"),
  create: (name: string) => invoke<Board>("board_create", { name }),
  rename: (id: string, name: string) => invoke<Board[]>("board_rename", { id, name }),
  remove: (id: string) => invoke<Board[]>("board_delete", { id }),
  reorder: (ids: string[]) => invoke<Board[]>("board_reorder", { ids }),
  /** «Nome (copia)» with copies of its boxes (alerts suspended). */
  duplicate: (id: string) => invoke<Board>("board_duplicate", { id }),
  /** Writes the dashboard to `path` (servers and requests by name, no secrets). */
  exportTo: (id: string, path: string) => invoke<void>("board_export", { id, path }),
  /** A new dashboard from a file of `exportTo`; boxes whose sources are missing here are left out. */
  importFrom: (path: string) => invoke<BoardImport>("board_import", { path }),
  /** Call `index` of a saved box's recipe, a GET of the personal API collection: the response body (JSON or text). */
  apiCall: (boxId: string, index: number, vars?: Record<string, string>) => invoke<unknown>("board_api_call", { boxId, index, vars: vars ?? null }),
  /** The alerts' state, by box id (src-tauri/src/mcp/board_alerts.rs). */
  alerts: () => invoke<Record<string, BoxAlertState>>("board_alerts_state"),
  /** «Controlla ora»: the box run now in the background engine. */
  alertCheck: (boxId: string) => invoke<BoxAlertState>("board_alert_check", { boxId }),
  /** Earlier versions of a box, newest first (src-tauri/src/mcp/box_versions.rs). */
  versions: (id: string) => invoke<BoxVersion[]>("box_versions", { id }),
  /** Puts back version `at`; the box as it is now becomes a version. */
  restore: (id: string, at: number) => invoke<McpSavedCall[]>("box_restore", { id, at }),
  /** The boxes removed lately from a dashboard. */
  removed: (board: string) => invoke<BoxVersion[]>("board_removed", { board }),
  restoreRemoved: (id: string) => invoke<McpSavedCall[]>("box_restore_removed", { id }),
};
export interface BoardImport {
  board: Board;
  imported: number;
  skipped: { title: string; why: string }[];
  alerts: number;
}
/** A box as it was, before a change («chat» or «utente») or its removal. */
export interface BoxVersion {
  at: number;
  by: string;
  note: string;
  call: McpSavedCall;
}
/** «Avvisa se…» on a box of a personal dashboard: run in the background every `everyMin` minutes. */
export interface BoxAlert {
  text: string;
  /** Body of a JavaScript function of `value` and `results`: the message when the user is to be told. */
  check: string;
  everyMin: number;
  enabled: boolean;
}
export interface BoxAlertState {
  active: boolean;
  message: string;
  since: number;
  lastRun: number;
  lastError?: string | null;
  failures: number;
  /** The box's dashboard. */
  board: string;
}
/** A box of a server's dashboard in «Servizi MCP»: a tool and its form's values (`{{nome}}` asked when it runs). */
export interface McpSavedCall {
  id: string;
  /** The server whose page shows it; "" for a box of a personal dashboard. */
  serverId: string;
  /** The personal dashboard it is on (src/lib/boards.ts); absent on a server's page. */
  board?: string;
  title: string;
  tool: string;
  values: Record<string, string>;
  view: "auto" | "table" | "list" | "text";
  /** 1 small, 2 medium, 3 large. */
  w: number;
  h: number;
  /** Dragged size, in the grid's 6 columns and 52 px rows: wins over w/h (src/features/boards/BoxGrid.tsx). */
  gw?: number;
  gh?: number;
  /** Minutes between automatic runs while the page is open (0: by hand). */
  refreshMin: number;
  /** A box built by Claude in the page's chat (src/lib/recipe.ts). */
  recipe?: import("./recipe").Recipe;
  /** How its table is shown (src/features/mcp/DataTable.tsx). */
  table?: import("../features/mcp/DataTable").TableOpts;
  /** Buttons on each row (src/lib/recipe.ts `RowAction`). */
  actions?: import("./recipe").RowAction[];
  /** «Avvisa se…» (personal dashboards only). */
  alert?: BoxAlert;
}

export const agentApi = {
  detect:(id: string) => invoke<DetectedAgent[]>("agent_detect", { id }),
  /** Claude Code's version on this Mac (null: not found). */
  detectLocal: () => invoke<string | null>("agent_detect_local"),
  /** `appPath`: the Laravel app it works on (default: the server's first). */
  launch: (id: string, agent: string, appPath?: string | null) => invoke<{ id: string; command: string; remotePort: number; firstMessage: string | null }>("agent_launch", { id, agent, appPath: appPath ?? null }),
  stop: (session: string) => invoke<void>("agent_stop", { session }),
  list: (id?: string) => invoke<AgentInfo[]>("agent_list", { id: id ?? null }),
  pending: () => invoke<AgentProposal[]>("agent_pending"),
  /** «Agente su tutti i server»: Claude Code on this Mac, read-only on every server with agents on. */
  launchFleet: () => invoke<{ id: string; command: string; remotePort: number; firstMessage: string | null }>("agent_fleet_launch"),
  fleetList: () => invoke<{ id: string; started: string; calls: number; servers: number }[]>("agent_fleet_list"),
  /** Brave mode: Claude Code on this Mac; the command goes to the Mac's terminal. */
  launchLocal: (id: string, appPath?: string | null) => invoke<{ id: string; command: string; remotePort: number; firstMessage: string | null }>("agent_launch_local", { id, appPath: appPath ?? null }),
  decide: (id: string, decision: { approve: boolean; sql?: string | null; reason?: string | null; files?: { path: string; content: string }[] | null; command?: string | null; autoMinutes?: number | null; always?: boolean; secret?: string | null; /** «Rispondi…»: a message, with approve false (not a rejection). */ message?: string | null }) =>
    invoke<void>("agent_decide", { id, decision }),
  changes: (session: string) => invoke<AgentFileChange[]>("agent_changes", { session }),
  revert: (session: string, path: string) => invoke<string>("agent_revert", { session, path }),
};

export const braveApi = {
  status: (id: string) => invoke<BraveStatus>("brave_status", { id }),
  list: () => invoke<BraveStatus[]>("brave_list"),
  /** Empty `password`: the sudo password saved for the server (Touch ID). */
  enable: (id: string, password: string, minutes: number, reason: string, scope: BraveScope) => invoke<BraveStatus>("brave_enable", { id, password: password || null, minutes, reason, scope }),
  disable: (id: string) => invoke<BraveStatus>("brave_disable", { id }),
  extend: (id: string, minutes: number, password?: string) => invoke<BraveStatus>("brave_extend", { id, minutes, password: password || null }),
  report: (id: string, hours: number | null) => invoke<BraveReport>("brave_report", { id, hours }),
  settings: () => invoke<BraveSettings>("brave_settings_get"),
  saveSettings: (settings: BraveSettings) => invoke<BraveSettings>("brave_settings_set", { settings }),
};

export interface NodeRedInfo {
  /** The editor's address (local end of the tunnel). */
  url: string;
  auth: boolean;
  version: string;
  /** When Skipper last saw a deploy (ISO), if ever. */
  lastDeploy?: string | null;
}

export interface NodeRedCopy {
  id: string;
  at: string;
  by: string;
  reason: string;
  flows: number;
  nodes: number;
}

/** One flow that changed (as in a Node-RED proposal): nodes added, removed, properties changed. */
export interface NodeRedFlowDiff {
  id: string;
  label: string;
  status: "added" | "removed" | "changed";
  added: string[];
  removed: string[];
  changed: { id: string; label: string; fields: [string, string, string][] }[];
  dangling: string[];
}
export interface NodeRedCopyDiff {
  /** The newest copy: compared with the flows of now. */
  withNow: boolean;
  flows: NodeRedFlowDiff[];
}
export interface NodeRedModule {
  module: string;
  version: string;
  /** On npm (null offline or not public). */
  latest: string | null;
  outdated: boolean;
  /** Node-RED's own nodes. */
  core: boolean;
  types: string[];
}
export interface NodeRedModules {
  version: string;
  latest: string | null;
  outdated: boolean;
  modules: NodeRedModule[];
}
export interface NodeRedInstalled {
  module: string;
  version: string;
  /** Updated over a loaded version: used after a restart. */
  restart: boolean;
}
/** A test of a Node-RED flow (see `src-tauri/src/nodered_test.rs`). */
export interface NodeRedExpect {
  node: string;
  port?: number;
  input?: boolean;
  count?: number;
  none?: boolean;
  msg?: unknown;
}

export interface NodeRedCase {
  name: string;
  input: { node: string; msg?: Record<string, unknown> };
  context?: { flow?: Record<string, unknown>; global?: Record<string, unknown> };
  expect: NodeRedExpect[];
  timeoutMs?: number;
}

export interface NodeRedCaseResult {
  name: string;
  ok: boolean;
  problems: string[];
  received: { node: string; what: string; count: number; msgs: unknown[] }[];
  errors: string[];
  ms: number;
}

export interface NodeRedRunResult {
  at: string;
  by: string;
  passed: number;
  failed: number;
  ms: number;
  cases: NodeRedCaseResult[];
  notes: string[];
  error?: string;
}

/** Where a flow can be copied: the source's tabs and the «Node-RED di prova» resources. */
export interface NodeRedCopyOptions {
  flows: { id: string; label: string }[];
  targets: { id: string; name: string; server: string }[];
}

export interface NodeRedSuite {
  id: string;
  name: string;
  /** The tab under test (id). */
  flow: string;
  description: string;
  cases: NodeRedCase[];
  stubs: string[];
  keep: string[];
  updated: string;
  by: string;
  last?: NodeRedRunResult;
}

export const noderedApi = {
  info: (id: string) => invoke<NodeRedInfo>("nodered_info", { id }),
  copies: (id: string) => invoke<NodeRedCopy[]>("nodered_copies", { id }),
  restore: (id: string, copyId: string) => invoke<void>("nodered_restore", { id, copyId }),
  /** `id`: the server or a resource of it. */
  detectService: (id: string, port: number) => invoke<NodeRedService | null>("nodered_detect_service", { id, port }),
  modules: (id: string) => invoke<NodeRedModules>("nodered_modules", { id }),
  install: (id: string, module: string, version?: string | null) => invoke<NodeRedInstalled>("nodered_install", { id, module, version: version ?? null }),
  copyDiff: (id: string, copyId: string) => invoke<NodeRedCopyDiff>("nodered_copy_diff", { id, copyId }),
  tests: (id: string) => invoke<NodeRedSuite[]>("nodered_tests", { id }),
  testRun: (id: string, suiteId: string) => invoke<NodeRedRunResult>("nodered_test_run", { id, suiteId }),
  testDelete: (id: string, suiteId: string) => invoke<void>("nodered_test_delete", { id, suiteId }),
  testImport: (id: string, json: string) => invoke<NodeRedSuite>("nodered_test_import", { id, json }),
  copyOptions: (id: string) => invoke<NodeRedCopyOptions>("nodered_copy_options", { id }),
  copyFlow: (id: string, flow: string, target: string) => invoke<string>("nodered_copy_flow", { id, flow, target }),
};

export const influxApi = {
  buckets: (id: string) => invoke<InfluxBucket[]>("influx_buckets", { id }),
  schema: (id: string, req: InfluxSchemaRequest) => invoke<string[]>("influx_schema", { id, req }),
  query: (id: string, flux: string, jobId: string, maxRows?: number) => invoke<InfluxResult>("influx_query", { id, flux, jobId, maxRows: maxRows ?? null }),
  cancel: (jobId: string) => invoke<boolean>("job_cancel", { jobId }),
};

export interface MqttOptions {
  /** 3 = MQTT 3.1.1, 5 = MQTT 5. */
  version: 3 | 5;
  /** Empty = skipper-<random> at each connection. */
  clientId: string;
  keepalive: number;
  cleanSession: boolean;
  tls: boolean;
  tlsInsecure: boolean;
  caPem: string;
  clientCertPem: string;
  clientKeyPem: string;
  lastWill: { topic: string; payload: string; qos: number; retain: boolean } | null;
}

export const emptyMqtt = (): MqttOptions => ({ version: 5, clientId: "", keepalive: 60, cleanSession: true, tls: false, tlsInsecure: false, caPem: "", clientCertPem: "", clientKeyPem: "", lastWill: null });

export interface S3Options {
  /** Empty = AWS (from the region). */
  endpoint: string;
  region: string;
  /** Empty = list the account's buckets. */
  bucket: string | null;
  pathStyle: boolean;
}

export interface ShareInfo {
  remoteRev?: string | null;
  updatedBy?: string | null;
  updatedAt?: string | null;
}

export interface TeamSettings {
  ssh: SshConfig;
  /** Archive directory on the server ("~/" = remote home). */
  dir: string;
  displayName: string;
}

export interface TeamStatus {
  settings: TeamSettings | null;
  joined: boolean;
  hasSshSecret: boolean;
  defaultDisplayName: string;
}

export interface SyncReport {
  added: string[];
  updated: string[];
  removed: string[];
  errors: string[];
  /** Servers whose API collection changed. */
  apiChanged?: string[];
  /** Passwordless sudo switched on by colleagues. */
  brave?: BraveNotice[];
  /** Investigations changed on this Mac (new, updated or deleted by colleagues). */
  investigations?: number;
}

export interface BraveNotice {
  serverId: string;
  serverName: string;
  by: string;
  since: string;
  until: string;
  reason: string;
  scope: BraveScope;
}

/** undefined = keep stored value, "" = remove, otherwise set. */
export interface SecretsInput {
  dbPassword?: string;
  sshSecret?: string;
  /** «Duplica»: secrets left empty are copied from this connection. */
  copyFrom?: string;
}

export interface TestResult {
  serverVersion: string;
  latencyMs: number;
  viaSsh: boolean;
}

export type AppError =
  | { kind: "hostKeyUnknown"; host: string; port: number; fingerprint: string; message: string }
  | { kind: "hostKeyChanged"; host: string; port: number; line: number; message: string }
  | { kind: "teamConflict"; updatedBy: string | null; updatedAt: string | null; deleted: boolean; message: string }
  | { kind: "sudoPassword"; message: string; wrong: boolean }
  | { kind: "other"; message: string };

export function toAppError(e: unknown): AppError {
  if (e && typeof e === "object" && "kind" in e) return e as AppError;
  return { kind: "other", message: String(e) };
}

export const DEFAULT_PORTS: Record<DbKind, number> = { mysql: 3306, postgres: 5432, redis: 6379, sqlite: 0, mssql: 1433, oracle: 1521, sftp: 22, s3: 0, mqtt: 1883, influx: 8086, rdp: 3389, vnc: 5900, nodered: 1880 };

export function emptyConnection(server?: ServerConfig): ConnectionConfig {
  const c: ConnectionConfig = {
    id: "",
    serverId: server?.id ?? "",
    name: "",
    kind: "mysql",
    group: "",
    color: null,
    production: false,
    tags: [],
    host: "127.0.0.1",
    port: 3306,
    username: "",
    database: "",
    sqlitePath: null,
    redisDb: 0,
    ssh: null,
    tlsInsecure: false,
    notes: "",
    appPath: null,
    share: null,
  };
  return server ? flatten(c, server) : c;
}

export const api = {
  listConnections: () => invoke<ConnectionConfig[]>("list_connections"),
  listServers: () => invoke<ServerConfig[]>("list_servers"),
  serverIdMap: () => invoke<Record<string, string>>("server_id_map"),
  /** sshSecret: undefined = keep, "" = remove. copyFrom: «Duplica», reuse that server's SSH secret. */
  saveServer: (server: ServerConfig, sshSecret?: string, copyFrom?: string, baseRev?: string, force = false) =>
    invoke<ServerConfig>("save_server", { server, sshSecret, copyFrom, baseRev, force }),
  /** Removes the server and all its resources. */
  deleteServer: (id: string, baseRev?: string, force = false) => invoke<void>("delete_server", { id, baseRev, force }),
  testServer: (server: ServerConfig, sshSecret?: string, copyFrom?: string) => invoke<TestResult>("test_server", { server, sshSecret, copyFrom }),
  /**
   * `baseRev`: team revision the form was opened on ("" = was not shared), so a colleague's
   * change is detected even after a background sync. `force`: overwrite after a conflict.
   */
  saveConnection: (config: ConnectionConfig, secrets: SecretsInput, baseRev?: string, force = false) =>
    invoke<ConnectionConfig>("save_connection", { config, secrets, baseRev, force }),
  deleteConnection: (id: string, baseRev?: string, force = false) => invoke<void>("delete_connection", { id, baseRev, force }),
  testConnection: (config: ConnectionConfig, secrets: SecretsInput) =>
    invoke<TestResult>("test_connection", { config, secrets }),
  openConnection: (id: string) => invoke<{ id: string; serverVersion: string }>("open_connection", { id }),
  closeConnection: (id: string) => invoke<void>("close_connection", { id }),
  listOpen: () => invoke<string[]>("list_open"),
  trustHostKey: (host: string, port: number) => invoke<void>("trust_host_key", { host, port }),
  hasSecrets: (id: string) => invoke<[boolean, boolean]>("has_secrets", { id }),
  teamStatus: () => invoke<TeamStatus>("team_status"),
  /** sshSecret: undefined = keep, "" = remove. */
  teamSaveSettings: (settings: TeamSettings, sshSecret?: string) => invoke<void>("team_save_settings", { settings, sshSecret }),
  teamInit: (passphrase: string) => invoke<void>("team_init", { passphrase }),
  teamJoin: (passphrase: string) => invoke<SyncReport>("team_join", { passphrase }),
  teamSync: () => invoke<SyncReport>("team_sync"),
  teamLeave: () => invoke<void>("team_leave"),
};

/** "2026-11-06T10:00:00Z" → local "06/11/2026 11:00". */
export function formatWhen(iso?: string | null): string {
  if (!iso) return "";
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleString("it-IT", { dateStyle: "short", timeStyle: "short" });
}

/**
 * Runs an action; if it fails because the SSH host key is unknown, asks the user
 * to trust the fingerprint and retries once.
 */
export async function withHostKeyPrompt<T>(action: () => Promise<T>): Promise<T> {
  try {
    return await action();
  } catch (e) {
    const err = toAppError(e);
    if (err.kind !== "hostKeyUnknown") throw err;
    const ok = await confirmDialog({
      title: `Prima connessione a ${err.host}:${err.port}`,
      body: `Fingerprint della host key:\n${err.fingerprint}\n\nVerifica che corrisponda al server. Salvarla in ~/.ssh/known_hosts e proseguire?`,
      confirmLabel: "Fidati e connetti",
    });
    if (!ok) throw { kind: "other", message: "Host key non accettata" } satisfies AppError;
    await api.trustHostKey(err.host, err.port);
    return action();
  }
}

// ---------- Phase 2: SQL ----------

export type Cell = string | null;

export interface ColumnMeta {
  name: string;
  typeName: string;
}

export interface ResultSet {
  columns: ColumnMeta[];
  rows: Cell[][];
  rowsAffected: number;
  truncated: boolean;
}

export interface QueryOutput {
  results: ResultSet[];
  error: string | null;
  elapsedMs: number;
  /** Oracle: changes waiting for COMMIT in this tab (autocommit off). */
  pending?: boolean | null;
}

export interface SchemaList {
  schemas: string[];
  current: string | null;
}

export type ObjectKind = "table" | "view" | "procedure" | "function" | "trigger";

export interface DbObject {
  name: string;
  kind: ObjectKind;
  rowEstimate: string | null;
  sizeBytes: string | null;
  comment: string | null;
}

export interface ColumnInfo {
  name: string;
  dataType: string;
  nullable: boolean;
  default: string | null;
  primaryKey: boolean;
  autoIncrement: boolean;
  generated: boolean;
  comment: string | null;
}

export interface TableInfo {
  columns: ColumnInfo[];
  indexes: ResultSet;
  foreignKeys: ResultSet;
}

export interface BrowseOptions {
  limit?: number;
  offset?: number;
  filter?: string;
  orderBy?: string;
  orderDesc?: boolean;
}

export type RowEdit =
  | { op: "insert"; values: Record<string, Cell> }
  | { op: "update"; key: Record<string, Cell>; values: Record<string, Cell> }
  | { op: "delete"; key: Record<string, Cell> };

export interface TableStats {
  general: {
    engine: string | null;
    collation: string | null;
    rowFormat: string | null;
    comment: string | null;
    partitioned: boolean;
    created: string | null;
    updated: string | null;
    analyzed: string | null;
  } | null;
  size: { rowsEstimate: number | null; data: number | null; index: number | null; toast: number | null; free: number | null; total: number | null; avgRow: number | null } | null;
  autoIncrement: { column: string; dataType: string; current: string; max: string; pct: number } | null;
  indexes: { name: string; columns: string[]; unique: boolean; primary: boolean; size: number | null; cardinality: number | null; uses: number | null }[] | null;
  activity: {
    reads: number | null;
    inserts: number | null;
    updates: number | null;
    deletes: number | null;
    fullScanReads: number | null;
    seqScans: number | null;
    idxScans: number | null;
    liveRows: number | null;
    deadRows: number | null;
    lastVacuum: string | null;
    lastAutovacuum: string | null;
  } | null;
  recent: {
    maxKey: RecentValue | null;
    dates: RecentValue[];
    skipped: string[];
  } | null;
  uptimeSecs: number | null;
  notes: string[];
}

export interface RecentValue {
  column: string;
  value: string | null;
  epoch: boolean;
  indexed: boolean;
}

export const sqlApi = {
  listSchemas: (id: string) => invoke<SchemaList>("list_schemas", { id }),
  /** Postgres: databases of the server (`schemas`) and the one in use (`current`). */
  listDatabases: (id: string) => invoke<SchemaList>("list_databases", { id }),
  /** Postgres: reconnects the resource to another database, until the app quits. */
  switchDatabase: (id: string, database: string) => invoke<void>("switch_database", { id, database }),
  listObjects: (id: string, schema: string) => invoke<DbObject[]>("list_objects", { id, schema }),
  describeTable: (id: string, schema: string, table: string) => invoke<TableInfo>("describe_table", { id, schema, table }),
  objectDdl: (id: string, schema: string, name: string, kind: string) =>
    invoke<string>("object_ddl", { id, schema, name, kind }),
  browseTable: (id: string, schema: string, table: string, options: BrowseOptions) =>
    invoke<{ sql: string; result: ResultSet }>("browse_table", { id, schema, table, options }),
  tableInfo: (id: string, schema: string, table: string, smallBytes: number, force = false) =>
    invoke<TableStats>("table_info", { id, schema, table, smallBytes, force }),
  tableDailyCounts: (id: string, schema: string, table: string, column: string, days = 30) =>
    invoke<[string, number][]>("table_daily_counts", { id, schema, table, column, days }),
  countRows: (id: string, schema: string, table: string, filter?: string) =>
    invoke<string>("count_rows", { id, schema, table, filter: filter || null }),
  runQuery: (id: string, sessionId: string, schema: string | null, sql: string, limit: number, queryId: string) =>
    invoke<QueryOutput>("run_query", { id, sessionId, schema, sql, limit, queryId }),
  cancelQuery: (id: string, queryId: string) => invoke<boolean>("cancel_query", { id, queryId }),
  closeSession: (id: string, sessionId: string) => invoke<void>("close_session", { id, sessionId }),
  /** Oracle: autocommit of an editor tab. */
  setAutocommit: (id: string, sessionId: string, on: boolean) => invoke<void>("set_autocommit", { id, sessionId, on }),
  /** Oracle: COMMIT (true) / ROLLBACK (false) of an editor tab. */
  endTransaction: (id: string, sessionId: string, commit: boolean) => invoke<void>("end_transaction", { id, sessionId, commit }),
  previewEdits: (id: string, schema: string, table: string, edits: RowEdit[]) =>
    invoke<string[]>("preview_edits", { id, schema, table, edits }),
  applyEdits: (id: string, schema: string, table: string, edits: RowEdit[]) =>
    invoke<{ applied: number; rowsAffected: number[] }>("apply_edits", { id, schema, table, edits }),
  listUsers: (id: string) => invoke<ResultSet>("list_users", { id }),
  userGrants: (id: string, user: string, host: string) => invoke<ResultSet>("user_grants", { id, user, host }),
  userCaps: (id: string) => invoke<UserCaps>("user_caps", { id }),
  userPrivileges: (id: string, user: string, host: string) => invoke<UserPrivileges>("user_privileges", { id, user, host }),
  previewUserOps: (id: string, ops: UserOp[]) => invoke<{ display: string }[]>("preview_user_ops", { id, ops }),
  applyUserOps: (id: string, ops: UserOp[]) => invoke<number>("apply_user_ops", { id, ops }),
  listProcesses: (id: string) => invoke<ResultSet>("list_processes", { id }),
};

// ---------- accounts ----------

export type Flavor = "mysql" | "mariadb" | "postgres";

export interface UserCaps {
  flavor: Flavor;
  version: string;
  currentUser: string;
  currentHost: string;
  /** Hint only: privileges through roles are not visible, the server decides. */
  canManage: boolean;
  canGrant: boolean;
  plugins: string[];
  roles: string[];
  databases: string[];
}

export type PrivScope =
  | { type: "global" }
  | { type: "database"; db: string }
  | { type: "schema"; schema: string }
  | { type: "table"; schema: string; table: string }
  | { type: "allTables"; schema: string };

export interface PrivEntry {
  scope: PrivScope;
  privs: string[];
  grantable: string[];
}

export interface UserPrivileges {
  entries: PrivEntry[];
  grants: string[];
  memberOf: string[];
}

export interface RoleAttrs {
  login?: boolean | null;
  superuser?: boolean | null;
  createdb?: boolean | null;
  createrole?: boolean | null;
  replication?: boolean | null;
  connLimit?: number | null;
  /** Timestamp, or "" for no expiry. */
  validUntil?: string | null;
}

type Acc = { user: string; host?: string };
export type UserOp =
  | ({ type: "create"; password?: string | null; plugin?: string | null; attrs?: RoleAttrs } & Acc)
  | ({ type: "setPassword"; password: string; plugin?: string | null } & Acc)
  | ({ type: "rename"; newUser: string; newHost?: string } & Acc)
  | ({ type: "drop"; reassignTo?: string | null } & Acc)
  | ({ type: "lock" } & Acc)
  | ({ type: "unlock" } & Acc)
  | ({ type: "expirePassword" } & Acc)
  | { type: "setAttrs"; user: string; attrs: RoleAttrs }
  | ({ type: "grant"; privs: string[]; scope: PrivScope; grantOption?: boolean; defaultPrivileges?: boolean } & Acc)
  | ({ type: "revoke"; privs: string[]; scope: PrivScope; defaultPrivileges?: boolean } & Acc)
  | { type: "grantRole"; user: string; role: string }
  | { type: "revokeRole"; user: string; role: string };

export function errMsg(e: unknown): string {
  return toAppError(e).message;
}

// ---------- Phase 3: Redis ----------

/** Binary-safe string: `hex` is present only for non-UTF-8 bytes and must be sent back as is. */
export interface RBytes {
  text: string;
  hex?: string;
}

export const rb = (text: string): RBytes => ({ text });

export type Reply =
  | { t: "nil" }
  | { t: "int"; v: number }
  | { t: "str"; v: RBytes }
  | { t: "status"; v: string }
  | { t: "err"; v: string }
  | { t: "arr"; v: Reply[] }
  | { t: "map"; v: [Reply, Reply][] }
  | { t: "double"; v: number }
  | { t: "bool"; v: boolean };

export interface KeyEntry {
  key: RBytes;
  kind: string;
  ttlMs: number;
}

export interface ScanPage {
  cursor: string;
  keys: KeyEntry[];
}

export interface StreamEntry {
  id: string;
  fields: [RBytes, RBytes][];
}

export type RValue =
  | { type: "none" }
  | { type: "string"; value: RBytes }
  | { type: "hash"; entries: [RBytes, RBytes][]; cursor: string }
  | { type: "list"; items: RBytes[]; offset: number }
  | { type: "set"; members: RBytes[]; cursor: string }
  | { type: "zset"; members: [RBytes, number][]; offset: number }
  | { type: "stream"; entries: StreamEntry[] }
  | { type: "other"; kind: string };

export interface KeyDetail {
  key: RBytes;
  kind: string;
  ttlMs: number;
  length: number;
  memory: number | null;
  encoding: string | null;
  value: RValue;
  truncated: boolean;
}

export interface ConsoleOutput {
  reply: Reply;
  elapsedMs: number;
  select: number | null;
}

export interface KeyMatch {
  el: RBytes;
  value: RBytes;
  extra: string | null;
}
export interface KeySearch {
  kind: string;
  matches: KeyMatch[];
  scanned: number;
  complete: boolean;
}

export interface StructMatch {
  kind: "table" | "view" | "column" | "index" | "foreignKey" | "procedure" | "function" | "trigger";
  object: string;
  objectKind: string;
  name: string | null;
  detail: string | null;
  field: "nome" | "dettaglio" | "commento" | "definizione";
  snippet: string | null;
}
export interface StructSearch {
  matches: StructMatch[];
  truncated: boolean;
  warnings: string[];
}

export const redisApi = {
  searchInKey: (id: string, db: number, key: RBytes, needle: string, caseSensitive: boolean, limit = 500) =>
    invoke<KeySearch>("redis_search_in_key", { id, db, key, needle, caseSensitive, limit }),
  databases: (id: string) => invoke<{ count: number; keyspace: [number, number][] }>("redis_databases", { id }),
  info: (id: string) => invoke<string>("redis_info", { id }),
  scan: (id: string, db: number, cursor: string, pattern: string, kind: string | null, count = 500) =>
    invoke<ScanPage>("redis_scan", { id, db, cursor, pattern, kind, count }),
  get: (id: string, db: number, key: RBytes, cursor = "0", count = 500) =>
    invoke<KeyDetail>("redis_get", { id, db, key, cursor, count }),
  exec: (id: string, db: number, args: (RBytes | string)[]) =>
    invoke<Reply>("redis_exec", { id, db, args: args.map((a) => (typeof a === "string" ? rb(a) : a)) }),
  console: (id: string, db: number, line: string) => invoke<ConsoleOutput>("redis_console", { id, db, line }),
  monitorStart: (id: string, monitorId: string, onLines: (lines: string[]) => void) => {
    const channel = new Channel<string[]>();
    channel.onmessage = onLines;
    return invoke<void>("redis_monitor_start", { id, monitorId, channel });
  },
  monitorStop: (id: string, monitorId: string) => invoke<boolean>("redis_monitor_stop", { id, monitorId }),
};

/** Runs a write command; a server error reply becomes an exception. */
export async function redisWrite(id: string, db: number, args: (RBytes | string)[]): Promise<Reply> {
  const r = await redisApi.exec(id, db, args);
  if (r.t === "err") throw { kind: "other", message: r.v } satisfies AppError;
  return r;
}

// ---------- Phase 5: SinLog tools ----------

export interface Disk {
  filesystem: string;
  mount: string;
  size: number;
  used: number;
  available: number;
  percent: number;
}

export interface Service {
  unit: string;
  description: string;
  active: string;
  sub: string;
  relevant: boolean;
  restarts: number | null;
  since: string | null;
  pid: number | null;
  memory: number | null;
  /** UnitFileState: enabled, disabled, static… */
  enabled: string | null;
  canReload: boolean;
  /** Its file changed on disk: daemon-reload needed. */
  needReload: boolean;
}

export type ServiceAction = "start" | "stop" | "restart" | "reload" | "enable" | "disable" | "reset-failed";

export interface UnitState {
  active: string;
  sub: string;
  enabled: string | null;
}

export interface UnitFile {
  unit: string;
  path: string;
  /** Installed by a package (/lib, /usr/lib): an upgrade overwrites it. */
  packaged: boolean;
  content: string;
  dropins: { path: string; content: string }[];
  overridePath: string;
  enabled: string | null;
  canReload: boolean;
  needReload: boolean;
}

export interface UnitSaveResult {
  path: string;
  backup: string | null;
  warnings: string;
  state: UnitState;
}

export interface DirEntry {
  path: string;
  name: string;
  bytes: number;
}

/** A folder analysed by «Spazio su disco» (`du` one level deep, on its filesystem). */
export interface DirScan {
  path: string;
  total: number;
  /** Sub-folders, largest first (at most 200). */
  entries: DirEntry[];
  /** Sub-folders not listed. */
  more: number;
  /** Files directly in the folder. */
  here: number;
  /** Files of 100 MB or more directly in the folder. */
  files: DirEntry[];
  /** Folders that could not be read (no permission). */
  denied: string[];
  /** Stopped by the time limit: sizes are lower than the real ones. */
  partial: boolean;
  sudo: boolean;
  elapsedMs: number;
}

/** Space that can be freed, with the command to do it (typed into a terminal, never run by Skipper). */
export interface DiskCandidate {
  id: string;
  label: string;
  bytes: number;
  command: string;
  risk: "sicuro" | "attenzione";
  note: string;
  /** Folder measured, symlinks resolved ("" = none: only for the whole disk). */
  path: string;
}

export interface ServerOverview {
  hostname: string;
  os: string;
  uptimeSecs: number;
  load: [number, number, number];
  cpus: number;
  memTotal: number;
  memAvailable: number;
  swapTotal: number;
  swapFree: number;
  disks: Disk[];
  services: Service[];
  systemd: boolean;
  /** HTTPS certificates of the sites in nginx/apache, soonest expiry first. */
  certs: Cert[];
  /** Containers by state; null when Docker is not installed. */
  docker: DockerSummary | null;
}

// ---------- Window lock (Touch ID) ----------

export interface LockState {
  locked: boolean;
  enabled: boolean;
  /** Touch ID / the Mac's password can be asked (macOS). */
  available: boolean;
}

export const lockApi = {
  state: () => invoke<LockState>("app_lock_state"),
  /** Touch ID; rejects when cancelled. */
  unlock: () => invoke<LockState>("app_unlock"),
  /** Turning it off asks for Touch ID. */
  set: (on: boolean) => invoke<LockState>("app_lock_set", { on }),
};

// ---------- Docker ----------

export interface DockerSummary {
  total: number;
  running: number;
  unhealthy: number;
  restarting: number;
  exited: number;
  /** What the monitor alerts on (unhealthy, crash loops, OOM…), one note each. */
  problems: string[];
  error: string | null;
}

export interface DockerInfo {
  installed: boolean;
  version: string | null;
  compose: string | null;
  error: string | null;
}

export interface DockerDetected {
  installed: boolean;
  version: string | null;
  /** Unix seconds of the last check. */
  at: number;
}

export interface DockerContainer {
  id: string;
  name: string;
  image: string;
  /** created, running, paused, restarting, removing, exited, dead */
  state: string;
  status: string;
  health: "healthy" | "unhealthy" | "starting" | null;
  ports: string;
  networks: string;
  project: string | null;
  service: string | null;
  created: string;
  restartCount: number | null;
  restartPolicy: string | null;
  exitCode: number | null;
  oomKilled: boolean;
  startedAt: string | null;
}

export interface DockerDfRow {
  kind: string;
  total: string;
  active: string;
  size: string;
  reclaimable: string;
}

export interface DockerOverview {
  containers: DockerContainer[];
  df: DockerDfRow[];
  error: string | null;
}

export interface DockerStatRow {
  /** Short id (12 characters). */
  id: string;
  name: string;
  cpu: number;
  mem: number;
  memLimit: number;
  memPct: number;
  /** Cumulative bytes since the container started. */
  netRx: number;
  netTx: number;
  blockRead: number;
  blockWrite: number;
  pids: number;
}

export interface DockerStatFrame {
  at: number;
  rows: DockerStatRow[];
}

export interface DockerImage {
  id: string;
  repository: string;
  tag: string;
  size: string;
  created: string;
  dangling: boolean;
  usedBy: string[];
}

export interface DockerVolume {
  name: string;
  driver: string;
  mountpoint: string;
  project: string | null;
  anonymous: boolean;
  usedBy: string[];
}

export interface DockerNetwork {
  id: string;
  name: string;
  driver: string;
  scope: string;
  internal: boolean;
  builtin: boolean;
  usedBy: string[];
}

export interface DockerResources {
  images: DockerImage[];
  volumes: DockerVolume[];
  networks: DockerNetwork[];
  df: DockerDfRow[];
  error: string | null;
}

export type DockerPrune = "container" | "image" | "volume" | "network" | "builder";

export type DockerAction = "start" | "stop" | "restart" | "pause" | "unpause" | "kill" | "rm";

export const dockerApi = {
  probe: (id: string) => invoke<DockerInfo>("docker_probe", { id }),
  detected: () => invoke<Record<string, DockerDetected>>("docker_detected"),
  /** `df`: also the disk usage (slow on big hosts: first load and manual refresh only). */
  overview: (id: string, df = false) => invoke<DockerOverview>("docker_overview", { id, df }),
  inspect: (id: string, container: string) => invoke<Record<string, unknown>>("docker_inspect", { id, container }),
  /** `names` only for the production log. */
  action: (id: string, containers: string[], names: string[], action: DockerAction) => invoke<string>("docker_action", { id, containers, names, action }),
  /** `docker stats` of the running containers, a frame every ~2 s, until `statsStop(streamId)`. */
  statsStart: (id: string, streamId: string, onFrame: (f: DockerStatFrame) => void) => {
    const channel = new Channel<DockerStatFrame>();
    channel.onmessage = onFrame;
    return invoke<void>("docker_stats_start", { id, streamId, channel });
  },
  statsStop: (streamId: string) => invoke<boolean>("job_cancel", { jobId: streamId }),
  resources: (id: string) => invoke<DockerResources>("docker_resources", { id }),
  /** Slow: Docker measures every volume. */
  volumeSizes: (id: string) => invoke<Record<string, string>>("docker_volume_sizes", { id }),
  remove: (id: string, kind: "image" | "volume" | "network", names: string[]) => invoke<string>("docker_remove", { id, kind, names }),
  /** Returns the space freed, when Docker says it. */
  prune: (id: string, what: DockerPrune, all: boolean) => invoke<string | null>("docker_prune", { id, what, all }),
};

export interface Cert {
  domain: string;
  notAfter: string;
  daysLeft: number;
}

export type LogSource = { type: "unit"; unit: string } | { type: "laravel" } | { type: "docker"; container: string };

export interface FailedJob {
  id: string;
  uuid: string | null;
  connection: string;
  queue: string;
  job: string;
  failedAt: string;
  exceptionHead: string;
  exception: string;
  payload: string;
  retryable: boolean;
}

export interface QueueSummary {
  queues: ResultSet;
  failedTotal: number;
  failed24h: number;
  failedByClass: ResultSet;
}

export interface PerConnection {
  id: string;
  name: string;
  rows: number;
  elapsedMs: number;
  error: string | null;
  truncated: boolean;
}

export interface ReplicaChannel {
  channel: string;
  source: string;
  ioRunning: string;
  sqlRunning: string;
  secondsBehind: number | null;
  lastError: string;
}

export interface Col {
  name: string;
  dataType: string;
  nullable: boolean;
  default: string | null;
}

export interface SchemaDiff {
  onlyInA: string[];
  onlyInB: string[];
  changed: {
    table: string;
    columns: { column: string; change: "missing" | "extra" | "changed"; a: Col | null; b: Col | null }[];
    indexes: { index: string; change: string; a: string | null; b: string | null }[];
  }[];
  identical: number;
  script: string;
}

export interface DiffRow {
  kind: "onlyA" | "onlyB" | "different";
  key: Cell[];
  changed: string[];
  a: Cell[];
  b: Cell[];
}

export interface DataDiff {
  keyColumns: string[];
  columns: string[];
  onlyAColumns: string[];
  onlyBColumns: string[];
  rowsA: number;
  rowsB: number;
  identical: number;
  different: number;
  onlyA: number;
  onlyB: number;
  rows: DiffRow[];
  truncated: boolean;
}

export interface DataDiffRequest {
  aSchema: string;
  aTable: string;
  bSchema: string;
  bTable: string;
  filter?: string | null;
  limit?: number;
}

/** «CPU e memoria»: a process (CPU 100 = one full core, as in `top`). */
export interface ProcInfo {
  pid: number;
  ppid: number;
  user: string;
  state: string;
  cpu: number;
  rss: number;
  swap: number;
  ageSecs: number;
  cpuSecs: number;
  threads: number;
  command: string;
  /** Key of its group. */
  group: string;
}
export interface ProcGroup {
  key: string;
  kind: "service" | "container" | "session" | "app" | "kernel" | "other";
  /** systemd unit (with .service), container name, app or program. */
  name: string;
  label: string;
  cpu: number;
  rss: number;
  swap: number;
  count: number;
}
export interface ProcAdvisory {
  id: string;
  label: string;
  detail: string;
  risk: "info" | "attenzione";
  /** Typed into a terminal, never run by Skipper. */
  command: string | null;
}
export interface ProcFrame {
  t: number;
  cores: number;
  load: [number, number, number];
  /** Percent of the whole machine. */
  cpu: { user: number; system: number; iowait: number; steal: number; idle: number; known: boolean };
  mem: { total: number; available: number; segments: { key: string; label: string; bytes: number }[]; swapTotal: number; swapUsed: number; pressure: string | null };
  psi: { cpu: number | null; memory: number | null; io: number | null } | null;
  groups: ProcGroup[];
  procs: ProcInfo[];
  advisories: ProcAdvisory[];
  mac: boolean;
}
export type ProcEvent = ({ kind: "frame" } & ProcFrame) | { kind: "error"; message: string };

/** «Sistema» (Uptime tile of Host). */
export interface HostSystem {
  os: string;
  kernel: string;
  kernelNewest: string | null;
  uptimeSecs: number;
  bootTime: string | null;
  boots: { start: string; end: string | null; clean: boolean | null; kernel: string }[];
  bootsSource: "last" | "journal" | "";
  rebootRequired: boolean;
  rebootPkgs: string[];
  /** null: no apt on the server. */
  updates: { name: string; from: string; to: string; security: boolean }[] | null;
  aptAgeDays: number | null;
  unattended: string | null;
  unattendedPeriodic: boolean | null;
  unattendedLog: string[];
  ntp: boolean | null;
  ntpSynced: boolean | null;
  timezone: string | null;
  advisories: ProcAdvisory[];
}
export interface OomKill {
  when: string;
  process: string;
  pid: number | null;
  unit: string | null;
}
/** «Diagnosi dei servizi» (Servizi in errore tile of Host). */
export interface ServicesDiag {
  units: {
    unit: string;
    description: string;
    active: string;
    sub: string;
    result: string;
    restarts: number;
    since: string | null;
    enabled: string | null;
    why: string;
    problem: "failed" | "loop";
    ooms: OomKill[];
    log: string[];
    triggeredBy: string | null;
  }[];
  more: number;
  ooms: OomKill[];
  journal: boolean;
  advisories: ProcAdvisory[];
}

export interface LivePoint {
  /** Unix ms. */
  t: number;
  cpu: number;
  iowait: number;
  memUsedPct: number;
  swapUsedPct: number;
  /** Bytes per second. */
  netRx: number;
  netTx: number;
  diskRead: number;
  diskWrite: number;
  load1: number;
}

export interface DashboardCheck {
  ok: boolean;
  latencyMs: number;
  version: string;
  error: string | null;
  jobsPending: number | null;
  failedTotal: number | null;
  failed24h: number | null;
  host: { diskMaxPercent: number; loadPerCpu: number; memAvailablePercent: number; failedUnits: string[]; cert: Cert | null } | null;
  hostError: string | null;
  replica: ReplicaChannel[] | null;
  redis: { usedMemory: number; maxmemory: number; evictedKeys: number; connectedClients: number; rejectedConnections: number; queuePending: number | null } | null;
  /** Computed by the backend (single source of the thresholds). */
  level: "ok" | "warn" | "bad";
  notes: string[];
  /** Why the check failed: "config" (host key, credentials) needs the user. */
  errorKind: "network" | "config" | null;
}

export const sinlogApi = {
  serverOverview: (id: string) => invoke<ServerOverview>("server_overview", { id }),
  /** «Spazio su disco» of `path` (id "local": this Mac). With `sudo`, see `serviceAction`. */
  diskScan: (id: string, path: string, sudo: boolean, password?: string, remember?: boolean) =>
    invoke<DirScan>("disk_scan", { id, path, sudo, password: password ?? null, remember: !!remember }),
  /** With `path` (not the root of its disk): only what is in that folder or contains it. */
  diskCandidates: (id: string, appPaths: string[], path?: string | null) => invoke<DiskCandidate[]>("disk_candidates", { id, appPaths, path: path ?? null }),
  /** Disks of this Mac (without macOS's internal volumes) and the home folder. */
  localDisks: () => invoke<{ home: string; disks: Disk[] }>("local_disks"),
  /** Service actions and unit files need root: without `password` Skipper tries sudo -n, the password
   *  saved for the server (after Touch ID), the one typed in the last 15 minutes. `remember` saves a typed one. */
  serviceAction: (id: string, unit: string, action: ServiceAction, password?: string, remember?: boolean) =>
    invoke<UnitState>("service_action", { id, unit, action, password: password ?? null, remember: !!remember }),
  unitFile: (id: string, unit: string) => invoke<UnitFile>("service_unit_file", { id, unit }),
  unitSave: (id: string, unit: string, path: string, content: string, restart: boolean, password?: string, remember?: boolean) =>
    invoke<UnitSaveResult>("service_unit_save", { id, unit, path, content, restart, password: password ?? null, remember: !!remember }),
  systemdReload: (id: string, password?: string, remember?: boolean) => invoke<void>("systemd_reload", { id, password: password ?? null, remember: !!remember }),
  /** A sudo password is saved for the server (Touch ID instead of typing it). */
  sudoSaved: (id: string) => invoke<boolean>("sudo_saved", { id }),
  sudoForget: (id: string) => invoke<void>("sudo_forget", { id }),
  /** `appPath`: the Laravel app whose log is read (default: the connection's). */
  logsStart: (id: string, streamId: string, source: LogSource, lines: number, onLines: (l: string[]) => void, appPath?: string | null) => {
    const channel = new Channel<string[]>();
    channel.onmessage = onLines;
    return invoke<void>("logs_start", { id, streamId, source, lines, appPath: appPath ?? null, channel });
  },
  logsStop: (streamId: string) => invoke<boolean>("job_cancel", { jobId: streamId }),
  /** Live CPU, memory, network and disk of a server: a point every 2 s until `logsStop(streamId)`. */
  liveStart: (id: string, streamId: string, onPoint: (p: LivePoint) => void) => {
    const channel = new Channel<LivePoint>();
    channel.onmessage = onPoint;
    return invoke<void>("host_live_start", { id, streamId, channel });
  },
  hostSystem: (id: string) => invoke<HostSystem>("host_system", { id }),
  /** Questo Mac: `brew services start|stop|restart <name>`. */
  localServiceAction: (name: string, action: "start" | "stop" | "restart") => invoke<string>("local_service_action", { name, action }),
  servicesDiagnosis: (id: string) => invoke<ServicesDiag>("services_diagnosis", { id }),
  /** «CPU e memoria» of a server (or "local"): a frame every 3 s until `logsStop(streamId)`. */
  procsStart: (id: string, streamId: string, onEvent: (e: ProcEvent) => void) => {
    const channel = new Channel<ProcEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("procs_start", { id, streamId, channel });
  },
  queueSummary: (id: string, schema: string) => invoke<QueueSummary>("queue_summary", { id, schema }),
  failedJobs: (id: string, schema: string, cls: string | null, limit: number, offset: number) =>
    invoke<{ total: number; jobs: FailedJob[] }>("failed_jobs", { id, schema, class: cls, limit, offset }),
  failedRetry: (id: string, schema: string, ids: number[]) => invoke<number>("failed_retry", { id, schema, ids }),
  failedForget: (id: string, schema: string, ids: number[]) => invoke<number>("failed_forget", { id, schema, ids }),
  multiQuery: (ids: string[], sql: string, limit: number) =>
    invoke<{ result: ResultSet; perConnection: PerConnection[] }>("multi_query", { ids, sql, limit }),
  replicaStatus: (id: string) => invoke<{ channels: ReplicaChannel[]; raw: ResultSet }>("replica_status", { id }),
  schemaDiff: (a: string, aSchema: string, b: string, bSchema: string) => invoke<SchemaDiff>("schema_diff", { a, aSchema, b, bSchema }),
  /** Row comparison; `onRows` receives rows read so far (and the total estimate). */
  dataDiff: (a: string, b: string, jobId: string, request: DataDiffRequest, onProgress: (rows: number, total: number | null, message: string | null) => void) => {
    const channel = new Channel<{ event: string; rows?: number; total?: number | null; message?: string | null }>();
    channel.onmessage = (e) => e.event === "progress" && onProgress(e.rows ?? 0, e.total ?? null, e.message ?? null);
    return invoke<DataDiff>("data_diff", { a, b, jobId, request, channel });
  },
  dashboardCheck: (id: string) => invoke<DashboardCheck>("dashboard_check", { id }),
};

// ---------- Editor & table tools ----------

export interface HistoryEntry {
  id: number;
  sql: string;
  schema: string | null;
  ranAt: string;
  elapsedMs: number;
  rows: number;
  error: string | null;
}

export interface SavedQuery {
  id: string;
  connId: string | null;
  name: string;
  sql: string;
  updatedAt: string;
}

export type DefaultValue = { type: "none" } | { type: "null" } | { type: "literal"; value: string } | { type: "expression"; value: string };

export interface ColumnDef {
  name: string;
  dataType: string;
  nullable: boolean;
  default: DefaultValue;
  autoIncrement: boolean;
  comment: string | null;
}

export type AlterOp =
  | { op: "addColumn"; def: ColumnDef; after: string | null }
  | { op: "modifyColumn"; name: string; old: ColumnDef; def: ColumnDef }
  | { op: "dropColumn"; name: string }
  | { op: "addIndex"; name: string; columns: string[]; unique: boolean }
  | { op: "dropIndex"; name: string };

export interface CsvPreview {
  delimiter: string;
  headers: string[];
  rows: string[][];
  size: number;
}

export type SearchEvent =
  | { event: "progress"; done: number; total: number; table: string }
  | { event: "match"; table: string; columns: string[]; result: ResultSet }
  | { event: "tableError"; table: string; message: string }
  | { event: "done"; tables: number; matches: number; elapsedMs: number; cancelled: boolean };

export const toolsApi = {
  schemaColumns: (id: string, schema: string) => invoke<Record<string, string[]>>("schema_columns", { id, schema }),
  historyList: (id: string, search: string, limit = 200) => invoke<HistoryEntry[]>("history_list", { id, search, limit }),
  historyClear: (id: string) => invoke<void>("history_clear", { id }),
  savedList: (id: string | null) => invoke<SavedQuery[]>("saved_list", { id }),
  savedUpsert: (query: Omit<SavedQuery, "updatedAt"> & { updatedAt?: string }) => invoke<SavedQuery>("saved_upsert", { query: { updatedAt: "", ...query } }),
  savedDelete: (id: string) => invoke<void>("saved_delete", { id }),
  previewAlter: (id: string, schema: string, table: string, ops: AlterOp[]) => invoke<string[]>("preview_alter", { id, schema, table, ops }),
  applyAlter: (id: string, schema: string, table: string, ops: AlterOp[]) => invoke<number>("apply_alter", { id, schema, table, ops }),
  importPreview: (options: { path: string; delimiter: string | null; header: boolean }) => invoke<CsvPreview>("import_preview", { options }),
  searchStructure: (id: string, schema: string, term: string) => invoke<StructSearch>("search_structure", { id, schema, term }),
  searchStart: (id: string, jobId: string, request: { schema: string; term: string; exact: boolean; limitPerTable?: number }, onEvent: (e: SearchEvent) => void) => {
    const channel = new Channel<SearchEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("search_start", { id, jobId, request, channel });
  },
  jobCancel: (jobId: string) => invoke<boolean>("job_cancel", { jobId }),
};

// ---------- Redis tools ----------

export type BulkAction = { type: "delete" } | { type: "expire"; seconds: number } | { type: "persist" };
export type WriteMode = "skip" | "overwrite";
export type QueuePart = "pending" | "reserved" | "delayed";

export interface MemoryReport {
  scanned: number;
  totalKeys: number;
  bytes: number;
  noTtl: number;
  prefixes: { prefix: string; keys: number; bytes: number; noTtl: number; types: Record<string, number> }[];
  biggest: { key: RBytes; kind: string; bytes: number; ttlMs: number }[];
  sampled: boolean;
  memoryUsage: boolean;
}

export type AnalysisEvent = { event: "progress"; scanned: number; total: number } | { event: "done"; report: MemoryReport } | { event: "failed"; message: string };

export interface LaravelQueue {
  prefix: string;
  name: string;
  pending: number;
  reserved: number;
  delayed: number;
}

export interface QueueJob {
  payload: RBytes;
  job: string;
  uuid: string | null;
  attempts: number | null;
  pushedAt: number | null;
  score: number | null;
  command: string | null;
}

export interface PubMsg {
  channel: string;
  pattern: string | null;
  payload: RBytes;
  atMs: number;
}

export const redisToolsApi = {
  bulkPreview: (id: string, db: number, pattern: string, kind: string | null, allKeys: boolean) =>
    invoke<{ count: number; sample: RBytes[]; complete: boolean }>("redis_bulk_preview", { id, db, pattern, kind, allKeys }),
  analyzeStart: (id: string, jobId: string, db: number, pattern: string, maxKeys: number, onEvent: (e: AnalysisEvent) => void) => {
    const channel = new Channel<AnalysisEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("redis_analyze_start", { id, jobId, db, pattern, maxKeys, channel });
  },
  laravelQueues: (id: string, db: number) => invoke<LaravelQueue[]>("redis_laravel_queues", { id, db }),
  queueJobs: (id: string, db: number, prefix: string, name: string, part: QueuePart, offset: number, count: number) =>
    invoke<{ total: number; jobs: QueueJob[] }>("redis_queue_jobs", { id, db, prefix, name, part, offset, count }),
  queueJobDelete: (id: string, db: number, prefix: string, name: string, part: QueuePart, payload: RBytes) =>
    invoke<number>("redis_queue_job_delete", { id, db, prefix, name, part, payload }),
  pubsubStart: (id: string, streamId: string, channels: string[], patterns: string[], onMsgs: (m: PubMsg[]) => void) => {
    const channel = new Channel<PubMsg[]>();
    channel.onmessage = onMsgs;
    return invoke<void>("redis_pubsub_start", { id, streamId, channels, patterns, channel });
  },
  pubsubChannels: (id: string, pattern: string) => invoke<[string, number][]>("redis_pubsub_channels", { id, pattern }),
  stop: (jobId: string) => invoke<boolean>("job_cancel", { jobId }),
};

// ---------- MQTT ----------

export interface MqttProps {
  contentType?: string;
  responseTopic?: string;
  correlationData?: string;
  messageExpiry?: number;
  userProperties?: [string, string][];
}

export interface MqttMsg {
  topic: string;
  payload: RBytes;
  qos: number;
  retain: boolean;
  atMs: number;
  props?: MqttProps;
}

export type MqttEvent = ({ type: "msg" } & MqttMsg) | { type: "state"; connected: boolean; error: string | null } | { type: "notice"; text: string };

export interface MqttStatus {
  connected: boolean;
  error: string | null;
  subscriptions: [string, number][];
}

export type MqttEncoding = "text" | "hex" | "base64";

export interface MqttPublish {
  topic: string;
  payload: string;
  encoding: MqttEncoding;
  qos: number;
  retain: boolean;
  props?: MqttProps;
}

/** Saved subscription. */
export interface MqttTopicData {
  topic: string;
  qos: number;
  color: string;
  /** false = switched off: stays in the list, not subscribed at connection. */
  active?: boolean;
}

/** Payload template (name + message). */
export type MqttTemplateData = MqttPublish & { name: string };

export interface MqttItem<T> {
  id: string;
  /** null = every broker (templates). */
  connId: string | null;
  kind: "topic" | "template" | "sent";
  data: T;
  updatedAt?: string;
}

export const mqttApi = {
  stream: (id: string, streamId: string, onEvents: (e: MqttEvent[]) => void) => {
    const channel = new Channel<MqttEvent[]>();
    channel.onmessage = onEvents;
    return invoke<void>("mqtt_stream", { id, streamId, channel });
  },
  stop: (streamId: string) => invoke<void>("job_cancel", { jobId: streamId }),
  status: (id: string) => invoke<MqttStatus>("mqtt_status", { id }),
  subscribe: (id: string, filters: [string, number][]) => invoke<MqttStatus>("mqtt_subscribe", { id, filters }),
  unsubscribe: (id: string, topics: string[]) => invoke<MqttStatus>("mqtt_unsubscribe", { id, topics }),
  publish: (id: string, message: MqttPublish) => invoke<void>("mqtt_publish", { id, message }),
  items: <T>(id: string, kind: MqttItem<T>["kind"]) => invoke<MqttItem<T>[]>("mqtt_items", { id, kind }),
  saveItem: <T>(item: MqttItem<T>) => invoke<MqttItem<T>>("mqtt_item_save", { item }),
  deleteItem: (id: string) => invoke<void>("mqtt_item_delete", { id }),
};

// ---------- Laravel ----------

/** A resource found in the app's .env (password included, never shown). */
export interface EnvResource {
  kind: DbKind;
  name: string;
  host: string;
  port: number;
  username: string;
  database: string | null;
  redisDb: number | null;
  password: string | null;
  mqtt: MqttOptions | null;
  influx: InfluxOptions | null;
  /** The .env keys it comes from, e.g. DB_*. */
  source: string;
  /** The server already has it. */
  exists: boolean;
}

export interface Migrations {
  ran: [string, number][];
  pending: string[] | null;
  filesNote: string | null;
}

export interface ArtisanCommand {
  name: string;
  description: string;
  arguments: { name: string; required: boolean; array: boolean; description: string }[];
  options: { name: string; shortcut: string | null; acceptValue: boolean; valueRequired: boolean; description: string; default: string | null }[];
}

export const laravelApi = {
  envResources: (id: string, app?: string | null) => invoke<EnvResource[]>("laravel_env_resources", { id, app: app ?? null }),
  migrations: (id: string, schema?: string | null) => invoke<Migrations>("laravel_migrations", { id, schema: schema ?? null }),
  artisanList: (id: string, app?: string | null) => invoke<ArtisanCommand[]>("laravel_artisan_list", { id, app: app ?? null }),
  action: (id: string, action: string, app?: string | null) => invoke<{ ok: boolean; output: string }>("laravel_artisan_action", { id, app: app ?? null, action }),
  state: (id: string, app?: string | null) => invoke<LaravelState>("laravel_app_state", { id, app: app ?? null }),
};

/** App down (`php artisan down`) and Horizon: running, paused, inactive, missing (not installed) or null (unknown). */
export interface LaravelState {
  down: boolean;
  horizon: "running" | "paused" | "inactive" | "missing" | null;
}

/** A resource config from a .env entry, on `server`. */
export function envToConnection(r: EnvResource, server: ServerConfig, base?: ConnectionConfig): ConnectionConfig {
  const c = base ?? emptyConnection(server);
  return {
    ...c,
    kind: r.kind,
    name: base?.name || r.name,
    host: r.host,
    port: r.port,
    username: r.username,
    database: r.database ?? "",
    redisDb: r.redisDb ?? 0,
    mqtt: r.kind === "mqtt" ? { ...(c.mqtt ?? emptyMqtt()), ...(r.mqtt ?? {}) } : c.mqtt,
    influx: r.kind === "influx" ? { ...(c.influx ?? emptyInflux()), ...(r.influx ?? {}) } : c.influx,
    appPath: base ? base.appPath : null,
  };
}

/** «Memoria dell'Assistente» (src-tauri/src/ai_memory.rs): rules the chats remember, general and per MCP server (id). */
export interface AiMemory {
  general: string;
  servers: Record<string, string>;
}
/** Characters of each part (as `ai_memory::MAX`). */
export const AI_MEMORY_MAX = 4000;
/** Tauri event: a chat changed the memory. */
export const AI_MEMORY_EVENT = "assistant-memory:changed";
export const aiMemoryApi = {
  get: () => invoke<AiMemory>("ai_memory_get"),
  save: (memory: AiMemory) => invoke<void>("ai_memory_set", { memory }),
};

/** «Ore lavorate» (src-tauri/src/worklog): settings of the hours that the MCP tool `worklog_hours` computes. */
export interface WorklogSchedule {
  days: number[];
  slots: [string, string][];
  gapMin: number;
  tailMin: number;
  maxDayMin: number;
  roundMin: number;
}
export interface WorklogTask {
  id: string;
  name: string;
}
export interface WorklogSettings {
  schedule: WorklogSchedule;
  /** Server ids, and "local" for this Mac. */
  sources: string[];
  /** cwd#branch (or cwd) → task registered before. */
  mappings: Record<string, WorklogTask>;
  /** Projects never counted: a folder name (any folder of the path) or a full path. */
  excluded: string[];
  /** «Riepilogo a fine giornata»: a notification after the last working slot. */
  reminder: boolean;
}
/** `worklog:reminder` (src-tauri/src/worklog/reminder.rs). */
export interface WorklogSummary {
  date: string;
  /** Minutes of the projects not registered yet. */
  minutes: number;
  projects: number;
  unassigned: number;
}
export const worklogApi = {
  settings: () => invoke<WorklogSettings>("worklog_settings_get"),
  saveSettings: (settings: WorklogSettings) => invoke<void>("worklog_settings_set", { settings }),
  snooze: (minutes: number) => invoke<void>("worklog_reminder_snooze", { minutes }),
};
