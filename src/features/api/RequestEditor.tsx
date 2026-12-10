/** Editor of a saved request (method, URL, parameters, body, headers, auth, options) and its response. */
import { json } from "@codemirror/lang-json";
import { html } from "@codemirror/lang-html";
import { xml } from "@codemirror/lang-xml";
import { EditorView } from "@codemirror/view";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import CodeMirror from "@uiw/react-codemirror";
import { Copy, Download, FileText, FolderOpen, History, Loader2, RotateCcw, Send, Trash2, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { errMsg } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { confirmDialog } from "../../lib/dialog";
import { formatJson, isJson } from "../../lib/json";
import { useTheme } from "../../lib/theme";
import { refreshMonitor, useMonitor } from "../../lib/monitor";
import { apiApi, METHODS, methodColor, newHealth, type ApiResponse, type Auth, type Body, type HealthConfig, type HistoryEntry, type Pair, type RequestData } from "./apiClient";
import { looksLikeCurl, parseCurl } from "./curl";
import { invoke } from "@tauri-apps/api/core";

export interface RunState {
  resp: ApiResponse | null;
  error: string | null;
  runId: string | null;
}

const tabCls = (on: boolean) => `px-2.5 py-1 ${on ? "border-b-2 border-sky-500 font-medium" : "border-b-2 border-transparent text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200"}`;

// ---------------------------------------------------------------- key/value rows

export function PairsEditor({ rows, onChange, files, placeholder = ["nome", "valore"] }: { rows: Pair[]; onChange: (r: Pair[]) => void; files?: boolean; placeholder?: [string, string] }) {
  // A trailing empty row is always there: typing in it adds a row.
  const shown = [...rows, { key: "", value: "", enabled: true }];
  const set = (i: number, p: Partial<Pair>) => {
    const next = shown.map((r, j) => (j === i ? { ...r, ...p } : r));
    onChange(next.filter((r, j) => j < rows.length || r.key || r.value));
  };
  return (
    <div className="space-y-1">
      {shown.map((r, i) => {
        const last = i === rows.length;
        return (
          <div key={i} className={`flex items-center gap-1.5 ${r.enabled ? "" : "opacity-50"}`}>
            <input type="checkbox" className={last ? "invisible" : ""} checked={r.enabled} onChange={(e) => set(i, { enabled: e.target.checked })} title="Attiva / disattiva senza cancellarla" />
            <input className="field w-0 flex-[2] py-1 font-mono text-xs" placeholder={placeholder[0]} value={r.key} onChange={(e) => set(i, { key: e.target.value })} />
            <input
              className="field w-0 flex-[3] py-1 font-mono text-xs"
              placeholder={r.file ? "percorso del file su questo computer" : placeholder[1]}
              value={r.value}
              onChange={(e) => set(i, { value: e.target.value })}
            />
            {files && (
              <button
                className={`rounded p-1 ${r.file ? "text-sky-600" : "text-zinc-400 hover:text-zinc-700"} ${last ? "invisible" : ""}`}
                title={r.file ? "File: clic per sceglierne un altro (tasto destro: torna testo)" : "Invia un file di questo computer"}
                onContextMenu={(e) => (e.preventDefault(), set(i, { file: false, value: "" }))}
                onClick={async () => {
                  const p = await openDialog({ multiple: false, directory: false });
                  if (typeof p === "string") set(i, { file: true, value: p });
                }}
              >
                <FolderOpen className="size-3.5" />
              </button>
            )}
            <button className={`rounded p-1 text-zinc-400 hover:text-red-600 ${last ? "invisible" : ""}`} title="Rimuovi" onClick={() => onChange(rows.filter((_, j) => j !== i))}>
              <X className="size-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
}

// ---------------------------------------------------------------- auth

export function AuthEditor({ auth, onChange, inheritLabel }: { auth: Auth; onChange: (a: Auth) => void; inheritLabel?: string }) {
  const types: [Auth["type"], string][] = [
    ...(inheritLabel ? [["inherit", inheritLabel] as [Auth["type"], string]] : []),
    ["none", "Nessuna"],
    ["bearer", "Bearer token"],
    ["basic", "Basic (utente e password)"],
    ["apikey", "API key"],
  ];
  const pick = (t: Auth["type"]): Auth =>
    t === "basic" ? { type: "basic", username: "", password: "" } : t === "bearer" ? { type: "bearer", token: "", prefix: "" } : t === "apikey" ? { type: "apikey", key: "X-API-Key", value: "", inQuery: false } : { type: t };
  const field = (label: string, value: string, set: (v: string) => void, ph = "") => (
    <label className="block">
      <span className="label">{label}</span>
      <input className="field font-mono text-xs" value={value} placeholder={ph} onChange={(e) => set(e.target.value)} />
    </label>
  );
  return (
    <div className="max-w-xl space-y-3">
      <select className="field w-auto" value={auth.type} onChange={(e) => onChange(pick(e.target.value as Auth["type"]))}>
        {types.map(([v, l]) => (
          <option key={v} value={v}>
            {l}
          </option>
        ))}
      </select>
      {auth.type === "bearer" && (
        <>
          {field("Token", auth.token, (token) => onChange({ ...auth, token }), "{{token}}")}
          {field("Prefisso", auth.prefix, (prefix) => onChange({ ...auth, prefix }), "Bearer")}
        </>
      )}
      {auth.type === "basic" && (
        <>
          {field("Utente", auth.username, (username) => onChange({ ...auth, username }))}
          {field("Password", auth.password, (password) => onChange({ ...auth, password }), "{{password}}")}
        </>
      )}
      {auth.type === "apikey" && (
        <>
          {field("Nome", auth.key, (key) => onChange({ ...auth, key }))}
          {field("Valore", auth.value, (value) => onChange({ ...auth, value }), "{{api_key}}")}
          <label className="flex items-center gap-2 text-xs">
            <input type="checkbox" checked={auth.inQuery} onChange={(e) => onChange({ ...auth, inQuery: e.target.checked })} /> nei parametri dell'indirizzo invece che negli header
          </label>
        </>
      )}
      <p className="text-xs text-zinc-500">Per non scrivere segreti nella richiesta usa una variabile segreta dell'ambiente, es. <code>{"{{token}}"}</code>: il valore resta nel portachiavi.</p>
    </div>
  );
}

// ---------------------------------------------------------------- body

function BodyEditor({ body, onChange, theme }: { body: Body; onChange: (b: Body) => void; theme: "light" | "dark" }) {
  const exts = useMemo(() => [json(), EditorView.lineWrapping], []);
  const plain = useMemo(() => [EditorView.lineWrapping], []);
  const types: [Body["type"], string][] = [
    ["none", "Nessuno"],
    ["json", "JSON"],
    ["text", "Testo / XML"],
    ["form", "Form (urlencoded)"],
    ["multipart", "Multipart (file)"],
    ["file", "File binario"],
  ];
  const textOf = (b: Body) => (b.type === "json" || b.type === "text" ? b.text : "");
  const pick = (t: Body["type"]): Body =>
    t === "json" ? { type: "json", text: textOf(body) } : t === "text" ? { type: "text", text: textOf(body), contentType: "text/plain" } : t === "form" || t === "multipart" ? { type: t, fields: body.type === "form" || body.type === "multipart" ? body.fields : [] } : t === "file" ? { type: "file", path: "", contentType: "" } : { type: "none" };
  const bad = body.type === "json" && body.text.trim() !== "" && !isJson(body.text) && !body.text.includes("{{");
  return (
    <div className="flex h-full min-h-0 flex-col gap-2">
      <div className="flex shrink-0 items-center gap-2 text-xs">
        <select className="field w-auto py-0.5 text-xs" value={body.type} onChange={(e) => onChange(pick(e.target.value as Body["type"]))}>
          {types.map(([v, l]) => (
            <option key={v} value={v}>
              {l}
            </option>
          ))}
        </select>
        {body.type === "json" && (
          <button className="btn px-2 py-0.5 text-xs" disabled={!isJson(body.text)} onClick={() => onChange({ ...body, text: formatJson(body.text) ?? body.text })} title="Indenta il JSON">
            <FileText className="size-3.5" /> Formatta
          </button>
        )}
        {bad && <span className="text-amber-600">JSON non valido</span>}
        {body.type === "text" && <input className="field w-64 py-0.5 font-mono text-xs" placeholder="Content-Type" value={body.contentType} onChange={(e) => onChange({ ...body, contentType: e.target.value })} />}
      </div>
      {(body.type === "json" || body.type === "text") && (
        <div className="min-h-0 flex-1 overflow-auto rounded border border-zinc-200 text-xs dark:border-zinc-800">
          <CodeMirror
            value={body.text}
            theme={theme}
            height="100%"
            className="h-full"
            basicSetup={{ foldGutter: true }}
            extensions={body.type === "json" ? exts : plain}
            onChange={(text) => onChange({ ...body, text })}
            placeholder={body.type === "json" ? '{ "nome": "{{variabile}}" }' : ""}
          />
        </div>
      )}
      {(body.type === "form" || body.type === "multipart") && (
        <div className="min-h-0 flex-1 overflow-auto">
          <PairsEditor rows={body.fields} onChange={(fields) => onChange({ ...body, fields })} files={body.type === "multipart"} placeholder={["campo", "valore"]} />
        </div>
      )}
      {body.type === "file" && (
        <div className="flex items-center gap-2">
          <input className="field flex-1 font-mono text-xs" placeholder="percorso del file su questo computer" value={body.path} onChange={(e) => onChange({ ...body, path: e.target.value })} />
          <button
            className="btn"
            onClick={async () => {
              const p = await openDialog({ multiple: false, directory: false });
              if (typeof p === "string") onChange({ ...body, path: p });
            }}
          >
            <FolderOpen className="size-4" /> Scegli…
          </button>
          <input className="field w-56 font-mono text-xs" placeholder="Content-Type" value={body.contentType} onChange={(e) => onChange({ ...body, contentType: e.target.value })} />
        </div>
      )}
      {body.type === "none" && <p className="text-xs text-zinc-500">Nessun body. Per GET e DELETE di solito non serve.</p>}
    </div>
  );
}

// ---------------------------------------------------------------- request editor

type ReqTab = "params" | "body" | "headers" | "auth" | "options" | "notes";

export function RequestEditor({
  id,
  data,
  onChange,
  run,
  onSend,
  onCancel,
  hasSsh,
  inheritedAuth,
  inheritedHeaders,
  historyVersion,
  onShowEntry,
  banner,
  envs,
  envId,
  agents,
}: {
  id: string;
  data: RequestData;
  onChange: (d: Partial<RequestData>) => void;
  run: RunState | undefined;
  onSend: () => void;
  onCancel: () => void;
  hasSsh: boolean;
  /** Folder auth used by «dalla cartella», for the label. */
  inheritedAuth: string;
  inheritedHeaders: Pair[];
  historyVersion: number;
  onShowEntry: (e: HistoryEntry) => void;
  /** Over the response (a response taken from the history). */
  banner?: React.ReactNode;
  /** Environments of the server, and the one chosen now (for a new health check). */
  envs: { id: string; name: string }[];
  envId: string | null;
  /** Agents enabled on the server. */
  agents: boolean;
}) {
  const { resolved } = useTheme();
  const [tab, setTab] = useState<ReqTab>("params");
  const editorPane = usePaneSize("api:editor", { axis: "y", def: 280, min: 110, max: 1200 });
  const running = !!run?.runId;
  const count = (ps: Pair[]) => ps.filter((p) => p.enabled && p.key).length;
  const nParams = count(data.params);
  const nHeaders = count(data.headers);

  // The query written in the URL goes into the parameters.
  const splitQuery = () => {
    const i = data.url.indexOf("?");
    if (i < 0) return;
    const add: Pair[] = data.url
      .slice(i + 1)
      .split("&")
      .filter(Boolean)
      .map((part) => {
        const e = part.indexOf("=");
        const dec = (s: string) => {
          try {
            return decodeURIComponent(s.replace(/\+/g, " "));
          } catch {
            return s;
          }
        };
        return { key: dec(e >= 0 ? part.slice(0, e) : part), value: e >= 0 ? dec(part.slice(e + 1)) : "", enabled: true };
      });
    onChange({ url: data.url.slice(0, i), params: [...data.params, ...add] });
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex shrink-0 items-center gap-2 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800">
        <select className={`field w-28 font-mono font-semibold ${methodColor(data.method)}`} value={METHODS.includes(data.method as never) ? data.method : "__custom"} onChange={(e) => onChange({ method: e.target.value === "__custom" ? data.method : e.target.value })}>
          {METHODS.map((m) => (
            <option key={m} value={m}>
              {m}
            </option>
          ))}
          {!METHODS.includes(data.method as never) && <option value="__custom">{data.method}</option>}
        </select>
        <input
          className="field min-w-0 flex-1 font-mono text-xs"
          placeholder="{{base_url}}/api/... — o incolla un comando curl"
          value={data.url}
          onChange={(e) => onChange({ url: e.target.value })}
          onBlur={splitQuery}
          onKeyDown={(e) => e.key === "Enter" && (e.preventDefault(), splitQuery(), onSend())}
          onPaste={(e) => {
            const t = e.clipboardData.getData("text");
            if (!looksLikeCurl(t)) return;
            e.preventDefault();
            try {
              const parsed = parseCurl(t, data);
              onChange(parsed);
            } catch (err) {
              onChange({ url: t.trim() });
              console.warn(err);
            }
          }}
          spellCheck={false}
        />
        {running ? (
          <button className="btn" onClick={onCancel} title="Annulla la richiesta in corso">
            <Loader2 className="size-4 animate-spin" /> Annulla
          </button>
        ) : (
          <button className="btn btn-primary" onClick={onSend} title="Invia (⌘Invio)">
            <Send className="size-4" /> Invia
          </button>
        )}
      </div>
      <div className="relative flex shrink-0 flex-col border-b border-zinc-200 dark:border-zinc-800" style={{ height: editorPane.size }}>
        {editorPane.handle}
        <div className="flex shrink-0 items-center gap-1 border-b border-zinc-200 px-2 text-xs dark:border-zinc-800">
          <button className={tabCls(tab === "params")} onClick={() => setTab("params")}>
            Parametri{nParams ? ` (${nParams})` : ""}
          </button>
          <button className={tabCls(tab === "body")} onClick={() => setTab("body")}>
            Body{data.body.type !== "none" ? ` · ${data.body.type}` : ""}
          </button>
          <button className={tabCls(tab === "headers")} onClick={() => setTab("headers")}>
            Header{nHeaders ? ` (${nHeaders})` : ""}
          </button>
          <button className={tabCls(tab === "auth")} onClick={() => setTab("auth")}>
            Auth{data.auth.type !== "inherit" && data.auth.type !== "none" ? ` · ${data.auth.type}` : ""}
          </button>
          <button className={tabCls(tab === "options")} onClick={() => setTab("options")}>
            Opzioni
          </button>
          <button className={tabCls(tab === "notes")} onClick={() => setTab("notes")}>
            Note{data.notes?.trim() ? " •" : ""}
          </button>
          <span className="ml-auto truncate text-zinc-500" title="Da dove parte la richiesta (scheda Opzioni)">
            {data.via === "direct" || !hasSsh ? "diretta da questo computer" : "tramite il server (SSH)"}
          </span>
        </div>
        <div className="min-h-0 flex-1 overflow-auto p-3">
          {tab === "params" && (
            <>
              <PairsEditor rows={data.params} onChange={(params) => onChange({ params })} placeholder={["parametro", "valore"]} />
              <p className="mt-2 text-xs text-zinc-500">
                Si aggiungono all'indirizzo (codificati). Una query scritta nell'URL finisce qui. Le variabili si scrivono <code>{"{{nome}}"}</code>; valori dinamici: <code>{"{{$uuid}}"}</code>, <code>{"{{$timestamp}}"}</code>, <code>{"{{$isoTimestamp}}"}</code>.
              </p>
            </>
          )}
          {tab === "body" && <BodyEditor body={data.body} onChange={(body) => onChange({ body })} theme={resolved} />}
          {tab === "headers" && (
            <>
              <PairsEditor rows={data.headers} onChange={(headers) => onChange({ headers })} placeholder={["header", "valore"]} />
              {inheritedHeaders.length > 0 && (
                <div className="mt-3 text-xs text-zinc-500">
                  Dalle cartelle (si possono sovrascrivere qui):
                  <ul className="mt-1 font-mono">
                    {inheritedHeaders.map((h, i) => (
                      <li key={i}>
                        {h.key}: {h.value}
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </>
          )}
          {tab === "auth" && <AuthEditor auth={data.auth} onChange={(auth) => onChange({ auth })} inheritLabel={`Dalla cartella (${inheritedAuth})`} />}
          {tab === "options" && (
            <div className="max-w-xl space-y-3 text-sm">
              <label className="block">
                <span className="label">Da dove parte</span>
                <select className="field" value={data.via} onChange={(e) => onChange({ via: e.target.value as RequestData["via"] })}>
                  <option value="auto">{hasSsh ? "Automatico: tramite il server" : "Automatico: da questo computer"}</option>
                  <option value="server" disabled={!hasSsh}>
                    Tramite il server (tunnel SSH: raggiunge localhost e la rete del server)
                  </option>
                  <option value="direct">Diretta da questo computer</option>
                </select>
              </label>
              <label className="block">
                <span className="label">Tempo massimo (secondi, 0 = nessun limite)</span>
                <input
                  type="number"
                  min={0}
                  className="field w-32"
                  value={data.timeoutMs == null ? 60 : data.timeoutMs / 1000}
                  onChange={(e) => onChange({ timeoutMs: e.target.value === "" ? null : Math.max(0, Number(e.target.value)) * 1000 })}
                />
              </label>
              <label className="flex items-center gap-2">
                <input type="checkbox" checked={data.followRedirects} onChange={(e) => onChange({ followRedirects: e.target.checked })} /> Segui i redirect (fino a 10)
              </label>
              <label className="flex items-center gap-2">
                <input type="checkbox" checked={data.tlsInsecure} onChange={(e) => onChange({ tlsInsecure: e.target.checked })} /> Accetta certificati non validi (autofirmati, scaduti)
              </label>
              <HealthOptions id={id} method={data.method} health={data.health} envs={envs} envId={envId} onChange={(health) => onChange({ health })} />
              <div className="border-t border-zinc-200 pt-3 dark:border-zinc-800">
                <label className="flex items-center gap-2">
                  <input type="checkbox" checked={data.agents !== false} onChange={(e) => onChange({ agents: e.target.checked })} /> Disponibile agli agenti
                </label>
                <p className="mt-1 text-xs text-zinc-500">
                  {agents
                    ? "Gli agenti avviati sul server la vedono con api_requests: le GET le chiamano da soli, gli altri metodi te li propongono e partono solo se approvi."
                    : "Gli agenti non sono attivi su questo server (si attivano nelle impostazioni del server)."}
                </p>
              </div>
            </div>
          )}
          {tab === "notes" && <textarea className="field h-full min-h-24 w-full font-mono text-xs" placeholder="Note sulla richiesta (a cosa serve, esempi, permessi)" value={data.notes ?? ""} onChange={(e) => onChange({ notes: e.target.value })} />}
        </div>
      </div>
      {banner}
      <ResponsePanel id={id} run={run} historyVersion={historyVersion} onShowEntry={onShowEntry} theme={resolved} />
    </div>
  );
}

// ---------------------------------------------------------------- health check

function HealthOptions({ id, method, health, envs, envId, onChange }: { id: string; method: string; health: HealthConfig | undefined; envs: { id: string; name: string }[]; envId: string | null; onChange: (h: HealthConfig) => void }) {
  const mon = useMonitor();
  const entry = mon?.entries[id];
  // Only methods that do not change data: the check runs unattended every few minutes.
  const safe = ["GET", "HEAD", "OPTIONS"].includes(method.toUpperCase());
  const on = !!health?.enabled && safe;
  const h = health ?? newHealth(envId);
  const set = (p: Partial<HealthConfig>) => {
    onChange({ ...h, ...p });
    // The monitor reads the saved request: give the save a moment.
    window.setTimeout(() => void refreshMonitor(), 800);
  };
  return (
    <div className="border-t border-zinc-200 pt-3 dark:border-zinc-800">
      <label className={`flex items-center gap-2 ${safe ? "" : "opacity-50"}`}>
        <input type="checkbox" disabled={!safe} checked={on} onChange={(e) => set(e.target.checked ? { ...(health ?? newHealth(envId)), enabled: true } : { enabled: false })} /> Controllo di salute nel monitoraggio
      </label>
      <p className="mt-1 text-xs text-zinc-500">
        {safe
          ? "Il monitoraggio la invia a ogni giro (come le risorse con l'occhio), la mostra nella Dashboard e avvisa con una notifica quando cambia stato. Vale solo su questo computer."
          : `Solo per GET, HEAD e OPTIONS: una ${method.toUpperCase()} partirebbe da sola ogni pochi minuti e potrebbe cambiare dati.`}
      </p>
      {on && (
        <div className="mt-2 grid grid-cols-2 gap-2">
          <label className="block">
            <span className="label">Stato atteso</span>
            <input className="field font-mono text-xs" placeholder="2xx" value={h.expect} onChange={(e) => set({ expect: e.target.value })} title="2xx, 200, 200,204, 2xx,301…" />
          </label>
          <label className="block">
            <span className="label">Tempo massimo (ms, oltre: attenzione)</span>
            <input type="number" min={0} className="field" value={h.maxMs ?? ""} onChange={(e) => set({ maxMs: e.target.value === "" ? null : Math.max(0, Number(e.target.value)) })} />
          </label>
          <label className="block">
            <span className="label">La risposta deve contenere</span>
            <input className="field font-mono text-xs" placeholder={'es. "status":"ok"'} value={h.contains} onChange={(e) => set({ contains: e.target.value })} />
          </label>
          <label className="block">
            <span className="label">Ambiente</span>
            <select className="field" value={h.envId ?? ""} onChange={(e) => set({ envId: e.target.value || null })}>
              <option value="">Nessuno</option>
              {envs.map((e) => (
                <option key={e.id} value={e.id}>
                  {e.name}
                </option>
              ))}
            </select>
          </label>
          {entry && (
            <p className={`col-span-2 text-xs ${entry.check.level === "ok" ? "text-emerald-600" : entry.check.level === "warn" ? "text-amber-600" : "text-red-600"}`}>
              Ultimo controllo alle {new Date(entry.at * 1000).toLocaleTimeString()}: {entry.check.level === "ok" ? `ok, ${entry.check.latencyMs} ms` : entry.check.notes.join(" · ")}
            </p>
          )}
        </div>
      )}
    </div>
  );
}

// ---------------------------------------------------------------- response

const fmtSize = (n: number) => (n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`);
const fmtMs = (n: number) => (n < 1000 ? `${n} ms` : `${(n / 1000).toFixed(2)} s`);
const statusCls = (s: number) => (s < 300 ? "bg-emerald-600" : s < 400 ? "bg-sky-600" : s < 500 ? "bg-amber-600" : "bg-red-600");
const header = (r: ApiResponse, name: string) => r.headers.find(([k]) => k.toLowerCase() === name)?.[1] ?? "";

function ResponsePanel({ id, run, historyVersion, onShowEntry, theme }: { id: string; run: RunState | undefined; historyVersion: number; onShowEntry: (e: HistoryEntry) => void; theme: "light" | "dark" }) {
  const [tab, setTab] = useState<"body" | "headers" | "history">("body");
  const [view, setView] = useState<"pretty" | "raw" | "preview">("pretty");
  const [hist, setHist] = useState<HistoryEntry[]>([]);
  const resp = run?.resp ?? null;
  useEffect(() => {
    if (tab !== "history") return;
    apiApi.history(id).then(setHist, () => setHist([]));
  }, [id, tab, historyVersion]);
  const ctype = resp ? header(resp, "content-type").toLowerCase() : "";
  const isImage = !!resp && ctype.startsWith("image/");
  const isHtml = ctype.includes("html");
  const pretty = useMemo(() => {
    if (!resp || resp.bodyBase64) return null;
    return formatJson(resp.body);
  }, [resp]);
  const lang = useMemo(() => {
    const ext = [EditorView.lineWrapping, EditorView.editable.of(false)];
    if (pretty !== null || ctype.includes("json")) return [json(), ...ext];
    if (isHtml) return [html(), ...ext];
    if (ctype.includes("xml")) return [xml(), ...ext];
    return ext;
  }, [pretty, ctype, isHtml]);
  const text = !resp ? "" : resp.bodyBase64 ? `(contenuto binario, ${fmtSize(resp.size)}${ctype ? `, ${ctype}` : ""}: usa «Salva»)` : view === "raw" ? resp.body : (pretty ?? resp.body);

  const saveBody = async () => {
    if (!resp) return;
    const name = (resp.url.split("?")[0].split("/").pop() || "risposta").replace(/[^\w.-]/g, "_");
    const ext = /\.\w+$/.test(name) ? "" : ctype.includes("json") ? ".json" : isHtml ? ".html" : ctype.includes("xml") ? ".xml" : resp.bodyBase64 ? "" : ".txt";
    const path = await saveDialog({ defaultPath: name + ext });
    if (path) await invoke("api_save_body", { path, body: resp.body, base64: resp.bodyBase64 });
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-1.5 text-xs dark:border-zinc-800">
        {resp ? (
          <>
            <span className={`rounded px-1.5 py-0.5 font-semibold text-white ${statusCls(resp.status)}`}>
              {resp.status} {resp.statusText}
            </span>
            <span title={`Primo byte dopo ${fmtMs(resp.ttfbMs)}`}>{fmtMs(resp.elapsedMs)}</span>
            <span>{fmtSize(resp.size)}</span>
            <span className="text-zinc-500">{resp.via === "server" ? "tramite il server" : "diretta"}</span>
            {resp.redirects.length > 0 && <span className="text-zinc-500" title={resp.redirects.map((r) => `${r.status} → ${r.url}`).join("\n")}>{resp.redirects.length} redirect</span>}
            {resp.truncated && <span className="text-amber-600">risposta troncata (troppo grande)</span>}
            <span className="truncate text-zinc-400" title={`${resp.url} · ${new Date(resp.at).toLocaleString()}`}>
              {new Date(resp.at).toLocaleTimeString()}
            </span>
          </>
        ) : run?.runId ? (
          <span className="flex items-center gap-1 text-zinc-500">
            <Loader2 className="size-3.5 animate-spin" /> in attesa della risposta…
          </span>
        ) : (
          <span className="text-zinc-500">Nessuna risposta: premi Invia (⌘Invio).</span>
        )}
        <div className="flex-1" />
        <div className="flex items-center">
          <button className={tabCls(tab === "body")} onClick={() => setTab("body")}>
            Body
          </button>
          <button className={tabCls(tab === "headers")} onClick={() => setTab("headers")}>
            Header{resp ? ` (${resp.headers.length})` : ""}
          </button>
          <button className={tabCls(tab === "history")} onClick={() => setTab("history")}>
            <History className="inline size-3.5" /> Cronologia
          </button>
        </div>
      </div>
      {run?.error && (
        <div className="flex shrink-0 items-start gap-2 bg-red-50 px-3 py-2 text-xs text-red-800 select-text dark:bg-red-950 dark:text-red-300">
          <span className="flex-1 whitespace-pre-wrap">{run.error}</span>
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-hidden">
        {tab === "body" && resp && (
          <div className="flex h-full flex-col">
            <div className="flex shrink-0 items-center gap-2 px-3 py-1 text-xs">
              <div className="flex overflow-hidden rounded-md border border-zinc-300 dark:border-zinc-700">
                {(["pretty", "raw", ...(isImage || isHtml ? ["preview" as const] : [])] as const).map((v) => (
                  <button key={v} className={`px-2 py-0.5 ${view === v ? "bg-zinc-200 dark:bg-zinc-800" : ""}`} onClick={() => setView(v)}>
                    {v === "pretty" ? "Formattato" : v === "raw" ? "Grezzo" : "Anteprima"}
                  </button>
                ))}
              </div>
              <span className="truncate text-zinc-500">{ctype}</span>
              <div className="flex-1" />
              <button className="btn px-2 py-0.5 text-xs" disabled={resp.bodyBase64} onClick={() => void navigator.clipboard.writeText(text)} title="Copia il body">
                <Copy className="size-3.5" />
              </button>
              <button className="btn px-2 py-0.5 text-xs" onClick={() => void saveBody().catch((e) => confirmDialog({ title: "Salvataggio non riuscito", body: errMsg(e), confirmLabel: "OK" }))} title="Salva il body in un file">
                <Download className="size-3.5" /> Salva
              </button>
            </div>
            <div className="min-h-0 flex-1 overflow-auto text-xs">
              {view === "preview" && isImage && resp.bodyBase64 ? (
                <div className="p-3">
                  <img alt="anteprima" className="max-w-full" src={`data:${ctype.split(";")[0]};base64,${resp.body}`} />
                </div>
              ) : view === "preview" && isHtml ? (
                <iframe title="anteprima" className="h-full w-full bg-white" sandbox="" srcDoc={resp.body} />
              ) : (
                <CodeMirror value={text} theme={theme} height="100%" className="h-full" basicSetup={{ foldGutter: true, highlightActiveLine: false }} extensions={lang} readOnly />
              )}
            </div>
          </div>
        )}
        {tab === "headers" && resp && (
          <div className="h-full overflow-auto p-3 text-xs">
            <table className="w-full font-mono select-text">
              <tbody>
                {resp.headers.map(([k, v], i) => (
                  <tr key={i} className="border-b border-zinc-100 align-top dark:border-zinc-800">
                    <td className="py-0.5 pr-3 font-semibold whitespace-nowrap">{k}</td>
                    <td className="py-0.5 break-all">{v}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            {resp.redirects.length > 0 && (
              <div className="mt-3">
                <div className="label">Redirect seguiti</div>
                {resp.redirects.map((r, i) => (
                  <div key={i} className="font-mono">
                    {r.status} → {r.url}
                  </div>
                ))}
              </div>
            )}
            <p className="mt-3 text-zinc-500">
              {resp.httpVersion} · {resp.url}
            </p>
          </div>
        )}
        {tab === "history" && (
          <div className="h-full overflow-auto text-xs">
            <div className="flex items-center gap-2 px-3 py-1.5 text-zinc-500">
              Ultime 20 risposte di questa richiesta (body fino a 1 MB).
              <div className="flex-1" />
              {hist.length > 0 && (
                <button
                  className="btn px-2 py-0.5 text-xs"
                  onClick={async () => {
                    if (!(await confirmDialog({ title: "Svuota la cronologia", body: "Cancellare le risposte salvate di questa richiesta?", confirmLabel: "Svuota", danger: true }))) return;
                    await apiApi.clearHistory(id);
                    setHist([]);
                  }}
                >
                  <Trash2 className="size-3.5" /> Svuota
                </button>
              )}
            </div>
            {hist.map((h) => (
              <button key={h.id} className="flex w-full items-center gap-2 border-b border-zinc-100 px-3 py-1 text-left hover:bg-zinc-50 dark:border-zinc-800 dark:hover:bg-zinc-900" onClick={() => onShowEntry(h)} title="Mostra questa risposta (e permette di ripristinare la richiesta)">
                <span className={`rounded px-1 font-semibold text-white ${statusCls(h.response.status)}`}>{h.response.status}</span>
                <span className={`w-14 font-mono ${methodColor(h.request.method)}`}>{h.request.method}</span>
                <span className="min-w-0 flex-1 truncate font-mono">{h.request.url}</span>
                {h.envName && <span className="text-zinc-500">{h.envName}</span>}
                <span>{fmtMs(h.response.elapsedMs)}</span>
                <span className="w-16 text-right">{fmtSize(h.response.size)}</span>
                <span className="w-36 text-right text-zinc-500">{new Date(h.response.at).toLocaleString()}</span>
              </button>
            ))}
            {!hist.length && <p className="px-3 py-2 text-zinc-500">Nessuna risposta salvata.</p>}
          </div>
        )}
      </div>
    </div>
  );
}

/** Banner over a response taken from the history. */
export function HistoryBanner({ entry, onRestore, onClose }: { entry: HistoryEntry; onRestore: () => void; onClose: () => void }) {
  return (
    <div className="flex shrink-0 items-center gap-2 border-b border-sky-200 bg-sky-50 px-3 py-1 text-xs text-sky-900 dark:border-sky-900 dark:bg-sky-950/40 dark:text-sky-200">
      <History className="size-3.5" /> Risposta dalla cronologia ({new Date(entry.response.at).toLocaleString()}
      {entry.envName ? `, ambiente ${entry.envName}` : ""})
      <div className="flex-1" />
      <button className="btn px-2 py-0.5 text-xs" onClick={onRestore} title="Rimette nell'editor metodo, indirizzo, parametri, header, body e auth di allora">
        <RotateCcw className="size-3.5" /> Ripristina la richiesta
      </button>
      <button className="rounded p-0.5 hover:bg-sky-100 dark:hover:bg-sky-900" onClick={onClose} title="Torna all'ultima risposta">
        <X className="size-3.5" />
      </button>
    </div>
  );
}

