/**
 * Collections from other tools: Insomnia (export v4), Postman (collection v2.x), OpenAPI 3 /
 * Swagger 2 (JSON or YAML), and the routes of a Laravel app. Everything becomes folders,
 * requests and environments of the server; ids are made here so parents can be wired.
 */
import { parse as parseYaml } from "yaml";
import { newRequest, type ApiItem, type Auth, type Body, type EnvVar, type LaravelRoute, type Pair, type RequestData } from "./apiClient";

export interface Imported {
  format: string;
  items: ApiItem[];
}

const uid = () => crypto.randomUUID();
const pair = (key: string, value: unknown, enabled = true): Pair => ({ key: String(key ?? ""), value: value == null ? "" : String(value), enabled });
/** `{{ _.name }}` (Insomnia) and `{{name}}` (Postman) → `{{name}}`. */
const vars = (s: unknown) => String(s ?? "").replace(/\{\{\s*_\.([\w.-]+)\s*\}\}/g, "{{$1}}");

export function parseImport(text: string, serverId: string, rootName: string): Imported {
  let doc: any;
  try {
    doc = JSON.parse(text);
  } catch {
    try {
      doc = parseYaml(text);
    } catch (e) {
      throw new Error(`il file non è né JSON né YAML (${e instanceof Error ? e.message : e})`);
    }
  }
  if (!doc || typeof doc !== "object") throw new Error("file vuoto o non riconosciuto");
  if (doc._type === "export" && Array.isArray(doc.resources)) return insomnia(doc, serverId, rootName);
  if (doc.info && Array.isArray(doc.item)) return postman(doc, serverId, rootName);
  if (doc.openapi || doc.swagger) return openapi(doc, serverId, rootName);
  throw new Error("formato non riconosciuto: servono un export di Insomnia (v4), una collection di Postman (v2) o una specifica OpenAPI/Swagger");
}

const folder = (serverId: string, name: string, parentId: string | null, sort: number, extra: Partial<ApiItem["data"]> = {}): ApiItem => ({
  id: uid(),
  serverId,
  kind: "folder",
  data: { name, parentId, sort, ...extra } as any,
});
const request = (serverId: string, data: RequestData): ApiItem => ({ id: uid(), serverId, kind: "request", data });
const env = (serverId: string, name: string, vs: EnvVar[], sort: number): ApiItem => ({ id: uid(), serverId, kind: "env", data: { name, vars: vs, sort } });

function guessBody(mime: string, text: string): Body {
  if (/json/i.test(mime) || (!mime && /^\s*[[{]/.test(text))) return { type: "json", text };
  return text ? { type: "text", text, contentType: mime } : { type: "none" };
}

// ---------------------------------------------------------------- Insomnia

function insomnia(doc: any, serverId: string, rootName: string): Imported {
  const res: any[] = doc.resources;
  const root = folder(serverId, rootName, null, Date.now());
  const items: ApiItem[] = [root];
  const ids = new Map<string, string>();
  const groups = res.filter((r) => r._type === "request_group");
  const workspaceIds = new Set(res.filter((r) => r._type === "workspace").map((r) => r._id));
  const parentOf = (p: string | undefined) => (p && ids.has(p) ? ids.get(p)! : root.id);
  // Groups in dependency order (a parent before its children).
  let pending = groups;
  for (let round = 0; pending.length && round < 50; round++) {
    const later: any[] = [];
    for (const g of pending) {
      if (g.parentId && !workspaceIds.has(g.parentId) && !ids.has(g.parentId) && groups.some((x) => x._id === g.parentId)) {
        later.push(g);
        continue;
      }
      const f = folder(serverId, g.name || "Cartella", parentOf(g.parentId), g.metaSortKey ?? 0, { headers: (g.headers ?? []).map((h: any) => pair(h.name, vars(h.value), !h.disabled)), auth: insomniaAuth(g.authentication) });
      ids.set(g._id, f.id);
      items.push(f);
    }
    pending = later;
  }
  for (const r of res.filter((r) => r._type === "request")) {
    const b = r.body ?? {};
    let body: Body = { type: "none" };
    if (b.mimeType === "application/x-www-form-urlencoded") body = { type: "form", fields: (b.params ?? []).map((p: any) => pair(p.name, vars(p.value), !p.disabled)) };
    else if (b.mimeType === "multipart/form-data") body = { type: "multipart", fields: (b.params ?? []).map((p: any) => ({ ...pair(p.name, p.type === "file" ? p.fileName : vars(p.value), !p.disabled), file: p.type === "file" })) };
    else if (b.fileName) body = { type: "file", path: b.fileName, contentType: b.mimeType ?? "" };
    else if (b.text != null) body = guessBody(b.mimeType ?? "", vars(b.text));
    const headers = (r.headers ?? []).filter((h: any) => !(body.type !== "none" && body.type !== "text" && /^content-type$/i.test(h.name))).map((h: any) => pair(h.name, vars(h.value), !h.disabled));
    items.push(
      request(
        serverId,
        newRequest(parentOf(r.parentId), r.metaSortKey ?? 0, {
          name: r.name || `${r.method} ${r.url}`,
          method: (r.method || "GET").toUpperCase(),
          url: vars(r.url),
          params: (r.parameters ?? []).map((p: any) => pair(p.name, vars(p.value), !p.disabled)),
          headers,
          body,
          auth: insomniaAuth(r.authentication) ?? { type: "inherit" },
          notes: r.description || undefined,
        }),
      ),
    );
  }
  // Environments: the base one merged into each sub-environment (or alone).
  const envs = res.filter((r) => r._type === "environment");
  const base = envs.find((e) => workspaceIds.has(e.parentId));
  const subs = envs.filter((e) => e !== base);
  const toVars = (data: any): EnvVar[] => Object.entries(data ?? {}).filter(([, v]) => typeof v !== "object").map(([k, v]) => ({ key: k, value: vars(v), enabled: true }));
  const baseVars = toVars(base?.data);
  (subs.length ? subs : base ? [base] : []).forEach((e, i) => {
    const own = toVars(e.data);
    const merged = [...baseVars.filter((b) => !own.some((o) => o.key === b.key)), ...own];
    if (merged.length) items.push(env(serverId, e === base ? `${rootName}` : `${rootName} · ${e.name}`, merged, Date.now() + i));
  });
  return { format: "Insomnia", items };
}

function insomniaAuth(a: any): Auth | undefined {
  if (!a || !a.type || a.disabled) return undefined;
  if (a.type === "basic") return { type: "basic", username: vars(a.username), password: vars(a.password) };
  if (a.type === "bearer") return { type: "bearer", token: vars(a.token), prefix: a.prefix ?? "" };
  if (a.type === "apikey") return { type: "apikey", key: vars(a.key), value: vars(a.value), inQuery: a.addTo === "queryParams" };
  return undefined;
}

// ---------------------------------------------------------------- Postman

function postmanAuth(a: any): Auth | undefined {
  if (!a?.type) return undefined;
  const get = (list: any[] | undefined, k: string) => vars((list ?? []).find((x: any) => x.key === k)?.value ?? "");
  if (a.type === "noauth") return { type: "none" };
  if (a.type === "basic") return { type: "basic", username: get(a.basic, "username"), password: get(a.basic, "password") };
  if (a.type === "bearer") return { type: "bearer", token: get(a.bearer, "token"), prefix: "" };
  if (a.type === "apikey") return { type: "apikey", key: get(a.apikey, "key"), value: get(a.apikey, "value"), inQuery: get(a.apikey, "in") === "query" };
  return undefined;
}

function postman(doc: any, serverId: string, rootName: string): Imported {
  const root = folder(serverId, doc.info?.name || rootName, null, Date.now(), { auth: postmanAuth(doc.auth) });
  const items: ApiItem[] = [root];
  const walk = (list: any[], parentId: string) =>
    list.forEach((it, i) => {
      if (Array.isArray(it.item)) {
        const f = folder(serverId, it.name || "Cartella", parentId, i, { auth: postmanAuth(it.auth) });
        items.push(f);
        walk(it.item, f.id);
        return;
      }
      const r = it.request ?? {};
      const u = typeof r.url === "string" ? { raw: r.url } : (r.url ?? {});
      let url = vars(u.raw ?? "");
      const params: Pair[] = (u.query ?? []).map((p: any) => pair(p.key, vars(p.value), !p.disabled));
      if (params.length) url = url.split("?")[0];
      const b = r.body ?? {};
      let body: Body = { type: "none" };
      if (b.mode === "raw") body = guessBody(b.options?.raw?.language === "json" ? "application/json" : "", vars(b.raw ?? ""));
      else if (b.mode === "urlencoded") body = { type: "form", fields: (b.urlencoded ?? []).map((p: any) => pair(p.key, vars(p.value), !p.disabled)) };
      else if (b.mode === "formdata") body = { type: "multipart", fields: (b.formdata ?? []).map((p: any) => ({ ...pair(p.key, p.type === "file" ? (Array.isArray(p.src) ? p.src[0] : p.src) : vars(p.value), !p.disabled), file: p.type === "file" })) };
      else if (b.mode === "file") body = { type: "file", path: b.file?.src ?? "", contentType: "" };
      const ctBody = body.type === "form" || body.type === "multipart";
      items.push(
        request(
          serverId,
          newRequest(parentId, i, {
            name: it.name || url,
            method: (r.method || "GET").toUpperCase(),
            url,
            params,
            headers: (r.header ?? []).filter((h: any) => !(ctBody && /^content-type$/i.test(h.key))).map((h: any) => pair(h.key, vars(h.value), !h.disabled)),
            body,
            auth: postmanAuth(r.auth) ?? { type: "inherit" },
            notes: typeof r.description === "string" ? r.description : r.description?.content,
          }),
        ),
      );
    });
  walk(doc.item, root.id);
  const vs: EnvVar[] = (doc.variable ?? []).filter((v: any) => v.key).map((v: any) => ({ key: v.key, value: vars(v.value), enabled: !v.disabled }));
  if (vs.length) items.push(env(serverId, doc.info?.name || rootName, vs, Date.now()));
  return { format: "Postman", items };
}

// ---------------------------------------------------------------- OpenAPI / Swagger

/** An example body from a JSON schema (examples first, then a skeleton). */
function example(schema: any, doc: any, depth = 0): unknown {
  if (!schema || depth > 6) return null;
  if (schema.$ref) {
    const path = String(schema.$ref).replace(/^#\//, "").split("/");
    let s = doc;
    for (const p of path) s = s?.[p.replace(/~1/g, "/").replace(/~0/g, "~")];
    return example(s, doc, depth + 1);
  }
  if (schema.example !== undefined) return schema.example;
  if (schema.default !== undefined) return schema.default;
  if (schema.enum?.length) return schema.enum[0];
  const all = schema.allOf ?? schema.oneOf ?? schema.anyOf;
  if (all?.length) return schema.allOf ? Object.assign({}, ...all.map((s: any) => example(s, doc, depth + 1) ?? {})) : example(all[0], doc, depth + 1);
  switch (schema.type) {
    case "object":
    case undefined:
      if (!schema.properties) return schema.type ? {} : null;
      return Object.fromEntries(Object.entries(schema.properties).map(([k, v]) => [k, example(v, doc, depth + 1)]));
    case "array":
      return [example(schema.items, doc, depth + 1)];
    case "integer":
    case "number":
      return 0;
    case "boolean":
      return false;
    default:
      return schema.format === "date-time" ? new Date(0).toISOString() : "";
  }
}

function openapi(doc: any, serverId: string, rootName: string): Imported {
  const name = doc.info?.title || rootName;
  const root = folder(serverId, name, null, Date.now());
  const items: ApiItem[] = [root];
  const tags = new Map<string, string>();
  const tagFolder = (t: string) => {
    if (!tags.has(t)) {
      const f = folder(serverId, t, root.id, tags.size);
      tags.set(t, f.id);
      items.push(f);
    }
    return tags.get(t)!;
  };
  let n = 0;
  for (const [path, ops] of Object.entries<any>(doc.paths ?? {})) {
    const common: any[] = ops.parameters ?? [];
    for (const m of ["get", "post", "put", "patch", "delete", "head", "options"]) {
      const op = ops[m];
      if (!op) continue;
      const ps: any[] = [...common, ...(op.parameters ?? [])].map((p) => (p.$ref ? resolveRef(p.$ref, doc) : p)).filter(Boolean);
      let body: Body = { type: "none" };
      const content = op.requestBody?.content ?? (op.requestBody?.$ref ? resolveRef(op.requestBody.$ref, doc)?.content : undefined);
      if (content) {
        const [mime, c] = Object.entries<any>(content)[0] ?? [];
        const ex = c?.example ?? (c?.examples ? (Object.values<any>(c.examples)[0]?.value ?? null) : example(c?.schema, doc));
        if (mime?.includes("json")) body = { type: "json", text: JSON.stringify(ex ?? {}, null, 2) };
        else if (mime === "application/x-www-form-urlencoded") body = { type: "form", fields: Object.keys(c?.schema?.properties ?? {}).map((k) => pair(k, "")) };
        else if (mime === "multipart/form-data") body = { type: "multipart", fields: Object.keys(c?.schema?.properties ?? {}).map((k) => pair(k, "")) };
        else if (mime) body = { type: "text", text: "", contentType: mime };
      }
      const swaggerBody = ps.find((p) => p.in === "body");
      if (swaggerBody) body = { type: "json", text: JSON.stringify(example(swaggerBody.schema, doc) ?? {}, null, 2) };
      items.push(
        request(
          serverId,
          newRequest(op.tags?.[0] ? tagFolder(op.tags[0]) : root.id, n++, {
            name: op.summary || op.operationId || `${m.toUpperCase()} ${path}`,
            method: m.toUpperCase(),
            url: `{{base_url}}${path}`,
            params: ps.filter((p) => p.in === "query").map((p) => pair(p.name, p.example ?? p.schema?.example ?? "", !!p.required)),
            headers: ps.filter((p) => p.in === "header").map((p) => pair(p.name, p.example ?? "", !!p.required)),
            body,
            notes: op.description || undefined,
          }),
        ),
      );
    }
  }
  const server = doc.servers?.[0]?.url ?? (doc.host ? `${doc.schemes?.[0] ?? "https"}://${doc.host}${doc.basePath ?? ""}` : "");
  items.push(env(serverId, name, [{ key: "base_url", value: String(server).replace(/\/$/, ""), enabled: true }], Date.now()));
  return { format: doc.openapi ? "OpenAPI" : "Swagger", items };
}

function resolveRef(ref: string, doc: any) {
  let s = doc;
  for (const p of ref.replace(/^#\//, "").split("/")) s = s?.[p];
  return s;
}

// ---------------------------------------------------------------- Laravel

const SKIP = /^(_ignition|_debugbar|telescope|horizon|livewire|sanctum\/csrf-cookie|up$|storage\/)/;

/** Requests for the routes not imported yet (same method and URI), in folders by URI prefix
 *  under `rootId`; `existing` are the requests already there. */
export function laravelItems(routes: LaravelRoute[], serverId: string, rootId: string, existing: { folders: ApiItem[]; requests: RequestData[] }): { items: ApiItem[]; skipped: number } {
  const have = new Set(existing.requests.map((r) => `${r.method} ${r.url.replace(/^\{\{\s*base_url\s*\}\}\/?/, "")}`));
  const folders = new Map<string, string>();
  for (const f of existing.folders) folders.set(`${(f.data as any).parentId}/${f.data.name}`, f.id);
  const items: ApiItem[] = [];
  const folderFor = (segments: string[]) => {
    let parent = rootId;
    for (const s of segments) {
      const k = `${parent}/${s}`;
      if (!folders.has(k)) {
        const f = folder(serverId, s, parent, folders.size);
        folders.set(k, f.id);
        items.push(f);
      }
      parent = folders.get(k)!;
    }
    return parent;
  };
  let skipped = 0;
  let n = 0;
  const shown = routes.filter((r) => !SKIP.test(r.uri));
  const segsOf = (r: LaravelRoute) => r.uri.split("/").filter((s) => s && !s.startsWith("{"));
  // A prefix becomes a folder when more than one route shares it: «api», then «api/users».
  const count = new Map<string, number>();
  for (const r of shown) {
    const s = segsOf(r);
    for (const k of [s[0], s[0] === "api" && s[1] ? `api/${s[1]}` : null]) if (k) count.set(k, (count.get(k) ?? 0) + 1);
  }
  for (const r of shown) {
    const segs = segsOf(r);
    const group: string[] = [];
    if (segs[0] && (count.get(segs[0]) ?? 0) > 1) {
      group.push(segs[0]);
      if (segs[0] === "api" && segs[1] && (count.get(`api/${segs[1]}`) ?? 0) > 1) group.push(segs[1]);
    }
    const isApi = segs[0] === "api" || r.middleware.some((m) => m === "api" || m.startsWith("auth:sanctum") || m.startsWith("auth:api"));
    for (const m of r.methods.filter((m) => m !== "PATCH" || !r.methods.includes("PUT"))) {
      const key = `${m} ${r.uri}`;
      if (have.has(key)) {
        skipped++;
        continue;
      }
      have.add(key);
      const notes = [r.action && `Azione: ${r.action}`, r.middleware.length ? `Middleware: ${r.middleware.join(", ")}` : "", r.domain ? `Dominio: ${r.domain}` : ""].filter(Boolean).join("\n");
      items.push(
        request(
          serverId,
          newRequest(folderFor(group), n++, {
            name: r.name ?? `${m} /${r.uri}`,
            method: m,
            url: `{{base_url}}/${r.uri}`,
            headers: isApi ? [pair("Accept", "application/json")] : [],
            body: ["POST", "PUT", "PATCH"].includes(m) ? { type: "json", text: "{\n  \n}" } : { type: "none" },
            notes,
          }),
        ),
      );
    }
  }
  return { items, skipped };
}
