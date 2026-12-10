/** curl ↔ request: «Incolla un curl» (also the ones copied from the browser) and «Copia come curl». */
import type { ApiRequest, Pair, RequestData } from "./apiClient";

/** Shell-like words: quotes, `\` escapes, `$'…'` (browsers use it), line continuations. */
export function shellWords(s: string): string[] {
  const out: string[] = [];
  let cur = "";
  let has = false;
  let i = 0;
  while (i < s.length) {
    const c = s[i];
    if (c === "\\" && (s[i + 1] === "\n" || (s[i + 1] === "\r" && s[i + 2] === "\n"))) {
      i += s[i + 1] === "\r" ? 3 : 2;
    } else if (/\s/.test(c)) {
      if (has) out.push(cur);
      cur = "";
      has = false;
      i++;
    } else if (c === "'") {
      const j = s.indexOf("'", i + 1);
      cur += s.slice(i + 1, j < 0 ? s.length : j);
      has = true;
      i = j < 0 ? s.length : j + 1;
    } else if (c === "$" && s[i + 1] === "'") {
      i += 2;
      while (i < s.length && s[i] !== "'") {
        if (s[i] === "\\" && i + 1 < s.length) {
          const n = s[i + 1];
          const map: Record<string, string> = { n: "\n", t: "\t", r: "\r", "\\": "\\", "'": "'", '"': '"', "0": "\0" };
          if (n === "x" || n === "u") {
            const len = n === "x" ? 2 : 4;
            cur += String.fromCharCode(parseInt(s.slice(i + 2, i + 2 + len), 16));
            i += 2 + len;
          } else {
            cur += map[n] ?? n;
            i += 2;
          }
        } else cur += s[i++];
      }
      i++;
      has = true;
    } else if (c === '"') {
      i++;
      while (i < s.length && s[i] !== '"') {
        if (s[i] === "\\" && i + 1 < s.length && '"\\$`\n'.includes(s[i + 1])) {
          if (s[i + 1] !== "\n") cur += s[i + 1];
          i += 2;
        } else cur += s[i++];
      }
      i++;
      has = true;
    } else if (c === "\\" && i + 1 < s.length) {
      cur += s[i + 1];
      has = true;
      i += 2;
    } else {
      cur += c;
      has = true;
      i++;
    }
  }
  if (has) out.push(cur);
  return out;
}

export const looksLikeCurl = (s: string) => /^\s*curl\s/i.test(s);

const pair = (key: string, value: string, extra: Partial<Pair> = {}): Pair => ({ key, value, enabled: true, ...extra });

/** The request described by a curl command (fields not in the command stay as they are). */
export function parseCurl(cmd: string, base: RequestData): RequestData {
  const w = shellWords(cmd.trim());
  if (w[0]?.toLowerCase() !== "curl") throw new Error("il testo non inizia con «curl»");
  let method = "";
  let url = "";
  const headers: Pair[] = [];
  const data: string[] = [];
  const form: Pair[] = [];
  let user: string | null = null;
  let get = false;
  let insecure = false;
  let follow = false;
  let maxTime: number | null = null;
  let dataFile: string | null = null;
  const takesValue = new Set(["-o", "--output", "-A", "--user-agent", "-e", "--referer", "--connect-timeout", "-w", "--write-out", "--retry", "-x", "--proxy", "--cacert", "--cert", "--key", "-c", "--cookie-jar"]);
  for (let i = 1; i < w.length; i++) {
    const a = w[i];
    const next = () => w[++i] ?? "";
    // --opt=value
    const eq = a.startsWith("--") && a.includes("=") ? a.indexOf("=") : -1;
    const name = eq > 0 ? a.slice(0, eq) : a;
    const val = () => (eq > 0 ? a.slice(eq + 1) : next());
    switch (name) {
      case "-X":
      case "--request":
        method = val().toUpperCase();
        break;
      case "-H":
      case "--header": {
        const h = val();
        const c = h.indexOf(":");
        // Accept-Encoding is not kept: Skipper asks for uncompressed responses.
        if (c > 0 && h.slice(0, c).trim().toLowerCase() !== "accept-encoding") headers.push(pair(h.slice(0, c).trim(), h.slice(c + 1).trim()));
        break;
      }
      case "-d":
      case "--data":
      case "--data-raw":
      case "--data-binary":
      case "--data-ascii":
      case "--json": {
        const d = val();
        if (d.startsWith("@") && name !== "--data-raw") dataFile = d.slice(1);
        else data.push(d);
        if (name === "--json") {
          if (!headers.some((h) => h.key.toLowerCase() === "content-type")) headers.push(pair("Content-Type", "application/json"));
          if (!headers.some((h) => h.key.toLowerCase() === "accept")) headers.push(pair("Accept", "application/json"));
        }
        break;
      }
      case "--data-urlencode": {
        const d = val();
        const e = d.indexOf("=");
        data.push(e >= 0 ? `${d.slice(0, e)}=${encodeURIComponent(d.slice(e + 1))}` : encodeURIComponent(d));
        break;
      }
      case "-F":
      case "--form": {
        const f = val();
        const e = f.indexOf("=");
        if (e > 0) {
          const v = f.slice(e + 1);
          form.push(v.startsWith("@") ? pair(f.slice(0, e), v.slice(1).replace(/;type=.*$/, ""), { file: true }) : pair(f.slice(0, e), v));
        }
        break;
      }
      case "-u":
      case "--user":
        user = val();
        break;
      case "-b":
      case "--cookie":
        headers.push(pair("Cookie", val()));
        break;
      case "-G":
      case "--get":
        get = true;
        break;
      case "-k":
      case "--insecure":
        insecure = true;
        break;
      case "-L":
      case "--location":
        follow = true;
        break;
      case "-m":
      case "--max-time":
        maxTime = Number(val()) * 1000 || null;
        break;
      case "--url":
        url = val();
        break;
      case "-I":
      case "--head":
        method = "HEAD";
        break;
      default:
        if (takesValue.has(name) && eq < 0) i++;
        else if (!a.startsWith("-") && !url) url = a;
    }
  }
  if (!url) throw new Error("nel comando curl manca l'indirizzo");
  // Query string → parameters.
  const params: Pair[] = [];
  const q = url.indexOf("?");
  if (q >= 0) {
    for (const part of url.slice(q + 1).split("&").filter(Boolean)) {
      const e = part.indexOf("=");
      const dec = (s: string) => {
        try {
          return decodeURIComponent(s.replace(/\+/g, " "));
        } catch {
          return s;
        }
      };
      params.push(pair(dec(e >= 0 ? part.slice(0, e) : part), e >= 0 ? dec(part.slice(e + 1)) : ""));
    }
    url = url.slice(0, q);
  }
  const ctIdx = headers.findIndex((h) => h.key.toLowerCase() === "content-type");
  const ct = ctIdx >= 0 ? headers[ctIdx].value.toLowerCase() : "";
  let body: RequestData["body"] = { type: "none" };
  if (get && data.length) {
    for (const d of data.join("&").split("&")) {
      const e = d.indexOf("=");
      params.push(pair(decodeURIComponent(e >= 0 ? d.slice(0, e) : d), e >= 0 ? decodeURIComponent(d.slice(e + 1)) : ""));
    }
  } else if (form.length) {
    body = { type: "multipart", fields: form };
  } else if (dataFile) {
    body = { type: "file", path: dataFile, contentType: ctIdx >= 0 ? headers[ctIdx].value : "" };
  } else if (data.length) {
    const text = data.join("&");
    if (ct.includes("json") || (!ct && /^\s*[[{]/.test(text))) body = { type: "json", text };
    else if (!ct || ct.includes("x-www-form-urlencoded")) {
      body = {
        type: "form",
        fields: text.split("&").map((d) => {
          const e = d.indexOf("=");
          const dec = (s: string) => {
            try {
              return decodeURIComponent(s.replace(/\+/g, " "));
            } catch {
              return s;
            }
          };
          return pair(dec(e >= 0 ? d.slice(0, e) : d), e >= 0 ? dec(d.slice(e + 1)) : "");
        }),
      };
    } else body = { type: "text", text, contentType: headers[ctIdx].value };
  }
  // The body type sets Content-Type by itself (multipart needs its boundary).
  const keepCt = body.type === "text" || body.type === "file" || (body.type === "json" && !ct.startsWith("application/json"));
  const hs = headers.filter((_, i) => i !== ctIdx || keepCt);
  let auth: RequestData["auth"] = base.auth;
  const authIdx = hs.findIndex((h) => h.key.toLowerCase() === "authorization");
  if (user !== null) {
    const c = user.indexOf(":");
    auth = { type: "basic", username: c >= 0 ? user.slice(0, c) : user, password: c >= 0 ? user.slice(c + 1) : "" };
  } else if (authIdx >= 0 && /^bearer\s+/i.test(hs[authIdx].value)) {
    auth = { type: "bearer", token: hs[authIdx].value.replace(/^bearer\s+/i, ""), prefix: "" };
    hs.splice(authIdx, 1);
  }
  return {
    ...base,
    method: method || (body.type !== "none" ? "POST" : "GET"),
    url,
    params,
    headers: hs,
    body,
    auth,
    tlsInsecure: insecure || base.tlsInsecure,
    followRedirects: follow || base.followRedirects,
    timeoutMs: maxTime ?? base.timeoutMs,
  };
}

const q = (s: string) => (/^[\w@%+=:,./-]+$/.test(s) ? s : `'${s.replace(/'/g, `'\\''`)}'`);

/** A resolved request (`api_resolve`: URL with its parameters, variables replaced) as curl. */
export function toCurl(r: ApiRequest): string {
  // One option per line, like the browsers; the URL right after «curl».
  const opts: string[] = [];
  const opt = (flag: string, value?: string) => opts.push(value === undefined ? flag : `${flag} ${q(value)}`);
  const method = r.method.toUpperCase();
  const hasBody = r.body.type !== "none";
  if (method === "HEAD") opt("-I");
  else if ((method !== "GET" || hasBody) && !(method === "POST" && hasBody)) opt("-X", method);
  for (const h of r.headers.filter((h) => h.enabled && h.key.trim())) opt("-H", `${h.key.trim()}: ${h.value}`);
  const a = r.auth;
  if (a.type === "basic") opt("-u", `${a.username}:${a.password}`);
  else if (a.type === "bearer") opt("-H", `Authorization: ${a.prefix.trim() || "Bearer"} ${a.token.trim()}`);
  else if (a.type === "apikey" && !a.inQuery && a.key.trim()) opt("-H", `${a.key.trim()}: ${a.value}`);
  const has = (n: string) => r.headers.some((h) => h.enabled && h.key.trim().toLowerCase() === n);
  const b = r.body;
  if (b.type === "json") {
    if (!has("content-type")) opt("-H", "Content-Type: application/json");
    opt("--data-raw", b.text);
  } else if (b.type === "text") {
    if (!has("content-type")) opt("-H", `Content-Type: ${b.contentType || "text/plain"}`);
    opt("--data-raw", b.text);
  } else if (b.type === "form") {
    for (const f of b.fields.filter((f) => f.enabled && f.key)) opt("--data-urlencode", `${f.key}=${f.value}`);
  } else if (b.type === "multipart") {
    for (const f of b.fields.filter((f) => f.enabled && f.key)) opt("-F", `${f.key}=${f.file ? "@" : ""}${f.value}`);
  } else if (b.type === "file") {
    if (!has("content-type") && b.contentType) opt("-H", `Content-Type: ${b.contentType}`);
    opt("--data-binary", `@${b.path}`);
  }
  if (r.tlsInsecure) opt("-k");
  if (r.followRedirects) opt("-L");
  if (r.timeoutMs) opt("-m", String(Math.ceil(r.timeoutMs / 1000)));
  const head = `curl ${q(r.url)}`;
  if (opts.length <= 1) return opts.length ? `curl ${opts[0]} ${q(r.url)}` : head;
  return [head, ...opts].join(" \\\n  ");
}
