/** API (tool of the server): types and backend calls (`src-tauri/src/api.rs`). */
import { invoke } from "@tauri-apps/api/core";

export interface Pair {
  key: string;
  value: string;
  enabled: boolean;
  /** Multipart: `value` is a path on this computer. */
  file?: boolean;
}

export type Body =
  | { type: "none" }
  | { type: "json"; text: string }
  | { type: "text"; text: string; contentType: string }
  | { type: "form"; fields: Pair[] }
  | { type: "multipart"; fields: Pair[] }
  | { type: "file"; path: string; contentType: string };

export type Auth =
  | { type: "inherit" }
  | { type: "none" }
  | { type: "basic"; username: string; password: string }
  | { type: "bearer"; token: string; prefix: string }
  | { type: "apikey"; key: string; value: string; inQuery: boolean };

export type Via = "auto" | "server" | "direct";

/** Window event (detail: server id): its API items were saved outside the API tool. */
export const API_CHANGED = "connector:api-changed";

export const METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"] as const;

/** What the backend sends. */
export interface ApiRequest {
  method: string;
  url: string;
  params: Pair[];
  headers: Pair[];
  body: Body;
  auth: Auth;
  via: Via;
  timeoutMs: number | null;
  followRedirects: boolean;
  tlsInsecure: boolean;
}

interface Placed {
  name: string;
  parentId: string | null;
  sort: number;
}

/** Health check in the monitor (personal: not shared with the team). */
export interface HealthConfig {
  enabled: boolean;
  /** «2xx» (also when empty), «200», «200,204»… */
  expect: string;
  maxMs: number | null;
  contains: string;
  envId: string | null;
}
export const newHealth = (envId: string | null): HealthConfig => ({ enabled: true, expect: "2xx", maxMs: 2000, contains: "", envId });

export type RequestData = Placed &
  ApiRequest & {
    notes?: string;
    health?: HealthConfig;
    /** false: agents on the server do not see it. */
    agents?: boolean;
  };
/** Headers and auth of a folder apply to the requests inside (auth «dalla cartella»). */
export type FolderData = Placed & { headers?: Pair[]; auth?: Auth; collapsed?: boolean };
export interface EnvVar {
  key: string;
  value: string;
  enabled: boolean;
  /** Value in the keychain (never in `value`). */
  secret?: boolean;
  /** Secret: the only host it may be sent to by the dashboards and the chat (src-tauri/src/api/strict.rs). */
  host?: string;
}
/** OAuth 2 of an environment (src-tauri/src/oauth.rs): its token is the secret `{{oauth_token}}`, sent only to `host`. */
export interface EnvOauth {
  authUrl: string;
  tokenUrl: string;
  clientId: string;
  scopes: string;
  grant: string;
  redirectPort?: number | null;
  host: string;
}
export interface EnvData {
  name: string;
  vars: EnvVar[];
  sort: number;
  oauth?: EnvOauth;
}
export interface OauthStatus {
  configured: boolean;
  connected: boolean;
  hasClientSecret: boolean;
  host: string;
}

export type ApiItem =
  | { id: string; serverId: string; kind: "folder"; data: FolderData; updatedAt?: string }
  | { id: string; serverId: string; kind: "request"; data: RequestData; updatedAt?: string }
  | { id: string; serverId: string; kind: "env"; data: EnvData; updatedAt?: string };
export type RequestItem = Extract<ApiItem, { kind: "request" }>;
export type FolderItem = Extract<ApiItem, { kind: "folder" }>;
export type EnvItem = Extract<ApiItem, { kind: "env" }>;

export interface ApiResponse {
  status: number;
  statusText: string;
  httpVersion: string;
  headers: [string, string][];
  body: string;
  bodyBase64: boolean;
  size: number;
  truncated: boolean;
  elapsedMs: number;
  ttfbMs: number;
  url: string;
  redirects: { status: number; url: string }[];
  via: "server" | "direct";
  at: string;
}

export interface HistoryEntry {
  id: number;
  request: ApiRequest;
  envName: string | null;
  response: ApiResponse;
}

export interface LaravelRoute {
  methods: string[];
  uri: string;
  name: string | null;
  action: string;
  middleware: string[];
  domain: string | null;
}

export const newRequest = (parentId: string | null, sort: number, over: Partial<RequestData> = {}): RequestData => ({
  name: "Nuova richiesta",
  parentId,
  sort,
  method: "GET",
  url: "",
  params: [],
  headers: [],
  body: { type: "none" },
  auth: { type: "inherit" },
  via: "auto",
  timeoutMs: null,
  followRedirects: true,
  tlsInsecure: false,
  ...over,
});

export const apiApi = {
  items: (serverId: string) => invoke<ApiItem[]>("api_items", { serverId }),
  save: (items: ApiItem[]) => invoke<ApiItem[]>("api_items_save", { items }),
  remove: (ids: string[]) => invoke<void>("api_items_delete", { ids }),
  envSecrets: (envId: string, values: Record<string, string | null>) => invoke<void>("api_env_secrets", { envId, values }),
  oauthStatus: (envId: string) => invoke<OauthStatus>("api_oauth_status", { envId }),
  oauthConnect: (envId: string, clientSecret: string | null, host: string) => invoke<OauthStatus>("api_oauth_connect", { envId, clientSecret, host }),
  oauthDisconnect: (envId: string) => invoke<OauthStatus>("api_oauth_disconnect", { envId }),
  send: (serverId: string, envId: string | null, request: ApiRequest, requestId: string | null, runId: string) =>
    invoke<ApiResponse>("api_send", { serverId, envId, request, requestId, runId }),
  cancel: (runId: string) => invoke<void>("api_cancel", { runId }),
  resolve: (envId: string | null, request: ApiRequest, mask: boolean) => invoke<ApiRequest>("api_resolve", { envId, request, mask }),
  history: (requestId: string) => invoke<HistoryEntry[]>("api_history", { requestId }),
  clearHistory: (requestId: string) => invoke<void>("api_history_clear", { requestId }),
  laravelRoutes: (serverId: string, app?: string | null) => invoke<{ routes: LaravelRoute[]; appUrl: string | null }>("api_laravel_routes", { serverId, app: app ?? null }),
};

/** The request to send: headers of the enclosing folders first, auth «dalla cartella»
 *  from the nearest folder that sets one. */
export function effective(req: RequestData, folders: Map<string, FolderData>): ApiRequest {
  const chain: FolderData[] = [];
  const seen = new Set<string>();
  for (let p = req.parentId; p && folders.has(p) && !seen.has(p); p = folders.get(p)!.parentId) {
    seen.add(p);
    chain.unshift(folders.get(p)!);
  }
  const own = new Set(req.headers.filter((h) => h.enabled && h.key.trim()).map((h) => h.key.trim().toLowerCase()));
  const inherited = chain.flatMap((f) => (f.headers ?? []).filter((h) => h.enabled && h.key.trim() && !own.has(h.key.trim().toLowerCase())));
  let auth = req.auth;
  if (auth.type === "inherit") auth = [...chain].reverse().find((f) => f.auth && f.auth.type !== "inherit")?.auth ?? { type: "none" };
  const { method, url, params, body, via, timeoutMs, followRedirects, tlsInsecure } = req;
  return { method, url, params, headers: [...inherited, ...req.headers], body, auth, via, timeoutMs, followRedirects, tlsInsecure };
}

export const METHOD_COLOR: Record<string, string> = {
  GET: "text-emerald-600 dark:text-emerald-400",
  POST: "text-amber-600 dark:text-amber-400",
  PUT: "text-sky-600 dark:text-sky-400",
  PATCH: "text-violet-600 dark:text-violet-400",
  DELETE: "text-red-600 dark:text-red-400",
};
export const methodColor = (m: string) => METHOD_COLOR[m.toUpperCase()] ?? "text-zinc-500";
