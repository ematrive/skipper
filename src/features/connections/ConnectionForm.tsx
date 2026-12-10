import { Bot, CheckCircle2, Database, FileSearch, Loader2, Lock, MonitorPlay, Plug, Save, Server, StickyNote, Tag, Trash2, Users, Workflow, XCircle } from "lucide-react";
import type { ReactNode } from "react";
import { useEffect, useRef, useState } from "react";
import {
  api,
  defaultAgent,
  DEFAULT_PORTS,
  emptyInflux,
  emptyNodeRed,
  emptyMqtt,
  envToConnection,
  laravelApi,
  noderedApi,
  type AgentOptions,
  type EnvResource,
  type ConnectionConfig,
  type InfluxOptions,
  type NodeRedOptions,
  type MqttOptions,
  flatten,
  type DbKind,
  type SecretsInput,
  type ServerConfig,
  type TestResult,
  toAppError,
  withHostKeyPrompt,
} from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";
import { HelpButton } from "../help/HelpButton";
import { syncTeam, useTeam } from "../team/team";
import { showGuide } from "../../lib/help";
import { isDesktop, isFiles, isWeb, KIND_NAME } from "../../lib/capabilities";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { removeEditorPage } from "../nodered/editorPage";
import { laravelApps, normAppPath } from "../laravel/apps";

interface Props {
  /** A resource (with serverId). */
  initial: ConnectionConfig;
  servers: ServerConfig[];
  onSaved: (c: ConnectionConfig) => void;
  onDeleted: (id: string) => void;
  /** Leave the form without saving. */
  onCancel: () => void;
  /** «Duplica»: id of the original connection, whose stored passwords are reused. */
  copyFrom?: string;
}

/** Empty field = keep the stored secret. Removing requires the explicit button. */
export function SecretField({
  label,
  stored,
  value,
  onChange,
  span = "col-span-2",
}: {
  span?: string;
  label: string;
  stored: boolean;
  value: string | undefined;
  onChange: (v: string | undefined) => void;
}) {
  const removing = value === "";
  return (
    <div className={span}>
      <label className="label flex items-center justify-between">
        <span>{label}</span>
        {stored && (
          <button
            type="button"
            className={`text-[11px] ${removing ? "text-sky-600" : "text-red-600"} hover:underline`}
            onClick={() => onChange(removing ? undefined : "")}
          >
            {removing ? "annulla rimozione" : "rimuovi"}
          </button>
        )}
      </label>
      <input
        className="field"
        type="password"
        disabled={removing}
        placeholder={removing ? "verrà rimossa al salvataggio" : stored ? "•••••• salvata" : ""}
        value={value ?? ""}
        onChange={(e) => onChange(e.target.value === "" ? undefined : e.target.value)}
      />
    </div>
  );
}

export const COLORS = ["#a1a1aa", "#0284c7", "#16a34a", "#ca8a04", "#9333ea", "#dc2626"];

/** Kinds a resource can be (SFTP is the server itself). */
const RESOURCE_KINDS = (Object.keys(KIND_NAME) as DbKind[]).filter((k) => k !== "sftp");

/** Form of a resource: a database, Redis or S3 reached from its server. */
/** Hosts of this computer: no certificate check there (`tls_checked` in src-tauri/src/drivers/mod.rs). */
const LOCAL_HOSTS = ["", "localhost", "127.0.0.1", "::1", "[::1]"];

export function ConnectionForm({ initial, servers, onSaved, onDeleted, onCancel, copyFrom }: Props) {
  const [c, setC] = useState<ConnectionConfig>(initial);
  const team = useTeam();
  const joined = !!team.status?.joined;
  const [secrets, setSecrets] = useState<SecretsInput>({});
  const [stored, setStored] = useState<[boolean, boolean]>([false, false]);
  const [busy, setBusy] = useState<"test" | "save" | null>(null);
  const [test, setTest] = useState<{ ok: true; r: TestResult } | { ok: false; msg: string; save?: boolean } | null>(null);
  const resultRef = useRef<HTMLDivElement>(null);
  // Bring the outcome into view: the buttons are pinned at the bottom, the user may be at the top.
  useEffect(() => {
    if (test) resultRef.current?.scrollIntoView({ behavior: "smooth", block: "nearest" });
  }, [test]);

  useEffect(() => {
    setC(initial);
    setSecrets({});
    setTest(null);
    const from = initial.id || copyFrom;
    if (from) api.hasSecrets(from).then(setStored).catch(() => {});
    else setStored([false, false]);
  }, [initial, copyFrom]);
  // Sent to the backend: on a duplicate the empty password fields reuse the original's.
  const sent: SecretsInput = copyFrom && !initial.id ? { ...secrets, copyFrom } : secrets;

  const set = <K extends keyof ConnectionConfig>(k: K, v: ConnectionConfig[K]) => setC((p) => ({ ...p, [k]: v }));
  const server = servers.find((s) => s.id === c.serverId);
  // Moving to another server: its tunnel, production flag and sharing apply.
  const setServer = (id: string) => {
    const s = servers.find((x) => x.id === id);
    if (s) setC((p) => flatten({ ...p, appPath: p.appPath === server?.appPath ? null : p.appPath }, s));
  };

  const changeKind = (kind: DbKind) =>
    setC((p) => ({
      ...p,
      kind,
      port: p.port === DEFAULT_PORTS[p.kind] || !p.port ? DEFAULT_PORTS[kind] : p.port,
      s3: kind === "s3" ? (p.s3 ?? { endpoint: "", region: "eu-south-1", bucket: null, pathStyle: false }) : p.s3,
      mqtt: kind === "mqtt" ? (p.mqtt ?? emptyMqtt()) : p.mqtt,
      influx: kind === "influx" ? (p.influx ?? emptyInflux()) : p.influx,
      nodered: kind === "nodered" ? (p.nodered ?? emptyNodeRed()) : p.nodered,
      host: (kind === "influx" || isDesktop(kind) || isWeb(kind)) && !p.host ? "127.0.0.1" : p.host,
    }));
  const ix = c.influx ?? emptyInflux();
  const nr = c.nodered ?? emptyNodeRed();
  const setNodeRed = (patch: Partial<NodeRedOptions>) => setC((p) => ({ ...p, nodered: { ...(p.nodered ?? emptyNodeRed()), ...patch } }));
  const setInflux = (patch: Partial<InfluxOptions>) => setC((p) => ({ ...p, influx: { ...(p.influx ?? emptyInflux()), ...patch } }));
  const mq = c.mqtt ?? emptyMqtt();
  const setMqtt = (patch: Partial<MqttOptions>) =>
    setC((p) => {
      const cur = p.mqtt ?? emptyMqtt();
      const next = { ...cur, ...patch };
      // TLS on/off moves the port between 1883 and 8883 if it was the standard one.
      const port = patch.tls !== undefined && patch.tls !== cur.tls && p.port === (cur.tls ? 8883 : 1883) ? (patch.tls ? 8883 : 1883) : p.port;
      return { ...p, mqtt: next, port };
    });
  const setS3 = (patch: Partial<NonNullable<ConnectionConfig["s3"]>>) =>
    setC((p) => ({ ...p, s3: { ...(p.s3 ?? { endpoint: "", region: "", bucket: null, pathStyle: false }), ...patch } }));

  // «Compila dal .env»: the resource of this kind in the Laravel app's .env.
  const envApp = c.appPath?.trim() || server?.appPath?.trim() || "";
  const canEnv = !!server?.ssh && !!envApp && !isFiles(c.kind) && !isDesktop(c.kind) && !isWeb(c.kind) && c.kind !== "sqlite";
  const [envMenu, setEnvMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [envNote, setEnvNote] = useState<string | null>(null);
  const fromEnv = async (e: React.MouseEvent) => {
    if (!server) return;
    const { clientX: x, clientY: y } = e;
    setEnvNote(null);
    try {
      const found = (await laravelApi.envResources(server.id, envApp)).filter((r) => r.kind === c.kind);
      const apply = (r: EnvResource) => {
        setC((p) => envToConnection(r, server, p));
        setSecrets((s) => ({ ...s, dbPassword: r.password ?? "" }));
        setEnvNote(`Compilata da ${envApp}/.env (${r.source}): controlla e salva.`);
      };
      if (!found.length) setEnvNote(`Nel .env di ${envApp} non c'è una risorsa ${KIND_NAME[c.kind]}.`);
      else if (found.length === 1) apply(found[0]);
      else setEnvMenu({ x, y, items: [{ header: "Quale?" }, ...found.map((r) => ({ label: `${r.name} · ${r.host}:${r.port}${r.database ? ` / ${r.database}` : ""}`, hint: r.source, onClick: () => apply(r) }))] });
    } catch (err) {
      setEnvNote(toAppError(err).message);
    }
  };

  const runTest = async () => {
    setBusy("test");
    setTest(null);
    try {
      const r = await withHostKeyPrompt(() => api.testConnection(c, sent));
      setTest({ ok: true, r });
    } catch (e) {
      setTest({ ok: false, msg: toAppError(e).message });
    } finally {
      setBusy(null);
    }
  };

  /** On a team conflict asks whether to overwrite; otherwise reloads the team's version. */
  const resolveConflict = async (e: unknown, retry: () => Promise<void>) => {
    const err = toAppError(e);
    if (err.kind !== "teamConflict") throw e;
    const overwrite = await confirmDialog({
      title: err.deleted ? "Rimossa dal team" : "Modificata da un collega",
      body: `${err.message}\n\n${
        err.deleted
          ? "Vuoi condividerla di nuovo con la tua versione?"
          : "Sovrascrivere con la tua versione? Altrimenti le tue modifiche vengono scartate e si carica quella del team."
      }`,
      confirmLabel: err.deleted ? "Condividi di nuovo" : "Sovrascrivi",
      danger: !err.deleted,
    });
    if (overwrite) return retry();
    await syncTeam();
    onCancel();
  };

  // The server's app path is inherited, not copied: a later change on the server applies here too.
  const payload: ConnectionConfig = { ...c, appPath: c.appPath?.trim() && normAppPath(c.appPath) !== normAppPath(server?.appPath ?? "") ? normAppPath(c.appPath) : null };
  const save = async () => {
    if (!server) {
      setTest({ ok: false, msg: "Scegli il server da cui si raggiunge la risorsa.", save: true });
      return;
    }
    setBusy("save");
    try {
      try {
        onSaved(await withHostKeyPrompt(() => api.saveConnection(payload, sent, baseRev)));
      } catch (e) {
        await resolveConflict(e, async () => onSaved(await api.saveConnection(payload, sent, baseRev, true)));
      }
    } catch (e) {
      setTest({ ok: false, msg: toAppError(e).message, save: true });
    } finally {
      setBusy(null);
    }
  };

  const dirty = JSON.stringify(c) !== JSON.stringify(initial) || Object.values(secrets).some((v) => v !== undefined);
  const cancel = async () => {
    if (dirty && !(await confirmDialog({ title: "Uscire senza salvare?", body: "Le modifiche non salvate andranno perse.", confirmLabel: "Esci senza salvare", danger: true }))) return;
    onCancel();
  };

  const remove = async () => {
    const ok = await confirmDialog({
      title: `Eliminare "${c.name}"?`,
      body: initial.share
        ? "Il server è condiviso con il team: la risorsa verrà eliminata anche per tutti i colleghi, insieme alla password salvata."
        : "La risorsa e la password salvata nel Portachiavi verranno rimosse. Il server resta.",
      confirmLabel: initial.share ? "Elimina per tutti" : "Elimina",
      danger: true,
    });
    if (!ok) return;
    try {
      try {
        await withHostKeyPrompt(() => api.deleteConnection(c.id, baseRev));
      } catch (e) {
        const err = toAppError(e);
        if (err.kind !== "teamConflict") throw e;
        const again = await confirmDialog({ title: "Modificata da un collega", body: `${err.message}\n\nEliminarla comunque per tutti?`, confirmLabel: "Elimina comunque", danger: true });
        if (!again) return;
        await api.deleteConnection(c.id, baseRev, true);
      }
      void removeEditorPage(initial);
      onDeleted(c.id);
    } catch (e) {
      setTest({ ok: false, msg: toAppError(e).message, save: true });
    }
  };

  // Team revision of the server this form started from (a background sync may refresh the stored copy).
  const baseRev = initial.share?.remoteRev ?? "";
  void joined;

  const ag = c.agent ?? defaultAgent();
  const setAg = (p: Partial<AgentOptions>) => set("agent", { ...ag, ...p });
  const notes = (
    <div className="flex flex-col gap-4">
      <Section icon={StickyNote} title="Note">
        <textarea className="field h-24 resize-y" value={c.notes} onChange={(e) => set("notes", e.target.value)} placeholder={isDesktop(c.kind) ? "Particolarità di questo PC o pannello (le note sul cliente stanno nel server)…" : "Particolarità di questo database (le note sul cliente stanno nel server)…"} />
      </Section>
      {!isFiles(c.kind) && !isDesktop(c.kind) && (
        <Section icon={Lock} title={<>Sola lettura <HelpButton topic="sicurezza#risorse-in-sola-lettura" /></>} hint={c.readOnly ? "attiva" : undefined}>
          <label className="flex cursor-pointer items-start gap-2 text-sm">
            <input type="checkbox" className="mt-1" checked={!!c.readOnly} onChange={(e) => set("readOnly", e.target.checked)} />
            <span>
              Niente modifiche da Skipper: query che scrivono, griglia, import, copie verso questa risorsa, comandi Redis e pubblicazioni MQTT vengono rifiutati, anche agli agenti.
              <span className="block text-xs text-zinc-500">Per le repliche: una scrittura sullo slave interrompe la replica.</span>
            </span>
          </label>
        </Section>
      )}
      {!isFiles(c.kind) && !isDesktop(c.kind) && (
        <Section icon={Bot} title={<>Agenti (MCP) <HelpButton topic="agenti" /></>} hint={server?.agents ? "accesso attivo sul server" : "accesso spento nel server"}>
          <div className="flex flex-col gap-2 text-sm">
            <label className="flex cursor-pointer items-center gap-2">
              <input type="checkbox" checked={ag.enabled} onChange={(e) => setAg({ enabled: e.target.checked })} /> Disponibile agli agenti avviati sul server (sola lettura)
            </label>
            <label className={`flex cursor-pointer items-start gap-2 ${ag.enabled ? "" : "opacity-50"}`}>
              <input type="checkbox" className="mt-1" checked={ag.maskAuto} disabled={!ag.enabled} onChange={(e) => setAg({ maskAuto: e.target.checked })} />
              <span>
                Maschera i dati personali
                <span className="block text-xs text-zinc-500">Colonne e campi JSON come email, telefono, codice fiscale, IBAN, indirizzo, e gli indirizzi email nei testi: all'agente arriva «m•••@e•••.it». Password e token sono sempre mascherati.</span>
              </span>
            </label>
            <label className={`flex flex-col gap-1 ${ag.enabled ? "" : "opacity-50"}`}>
              <span className="text-xs text-zinc-500">Altre colonne da mascherare (separate da virgola; «colonna» o «tabella.colonna»)</span>
              <input
                className="field"
                disabled={!ag.enabled}
                value={ag.maskColumns.join(", ")}
                onChange={(e) => setAg({ maskColumns: e.target.value.split(",").map((x) => x.trim()) })}
                onBlur={() => setAg({ maskColumns: ag.maskColumns.filter(Boolean) })}
                placeholder="es. nome, cognome, clienti.ragione_sociale"
              />
            </label>
          </div>
        </Section>
      )}
    </div>
  );

  return (
    <div className="flex h-full flex-col overflow-y-auto">
      <div className="mx-auto flex w-full max-w-3xl flex-1 flex-col gap-4 p-6 pb-0 xl:max-w-6xl">
        <header className="flex items-center gap-3">
          <h1 className="text-lg font-semibold">{c.id ? `Modifica: ${initial.name}` : copyFrom ? "Duplica risorsa" : "Nuova risorsa"}</h1>
          {c.production && <span className="rounded bg-red-600 px-1.5 text-[11px] font-bold text-white">PRODUZIONE</span>}
          {c.share && <span className="flex items-center gap-1 rounded bg-sky-600 px-1.5 text-[11px] font-bold text-white" title="Il server è condiviso con il team: anche questa risorsa"><Users className="size-3" /> TEAM</span>}
          <span className="text-zinc-500">{KIND_NAME[c.kind]}</span>
          <div className="flex-1" />
          <HelpButton topic="connessioni" />
        </header>

        {/* Two columns on wide screens: identity on the left, how to reach it on the right. */}
        <div className="grid items-start gap-4 xl:grid-cols-2">
          <div className="flex flex-col gap-4">
        <Section icon={Tag} title="Generale">
          <div className="grid grid-cols-6 gap-3">
            <div className="col-span-3">
              <label className="label">Nome</label>
              <input className="field" value={c.name} onChange={(e) => set("name", e.target.value)} placeholder="app" autoFocus={!c.id} />
            </div>
            <div className="col-span-3">
              <label className="label">Server</label>
              <select className="field" value={c.serverId} onChange={(e) => setServer(e.target.value)}>
                {!server && <option value="">— scegli —</option>}
                {servers.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.group && s.group !== s.name ? `${s.group} › ` : ""}
                    {s.name}
                    {s.production ? " (produzione)" : ""}
                  </option>
                ))}
              </select>
            </div>
            <div className="col-span-2">
              <label className="label">Tipo</label>
              <select className="field" value={c.kind} onChange={(e) => changeKind(e.target.value as DbKind)}>
                {RESOURCE_KINDS.map((k) => (
                  <option key={k} value={k}>
                    {KIND_NAME[k]}
                  </option>
                ))}
              </select>
            </div>
            <div className="col-span-4">
              <label className="label">Tag (separati da virgola)</label>
              <input
                className="field"
                value={c.tags.join(", ")}
                onChange={(e) =>
                  set(
                    "tags",
                    e.target.value
                      .split(",")
                      .map((t) => t.trim())
                      .filter(Boolean),
                  )
                }
                placeholder="app"
              />
            </div>
          </div>
        </Section>

        {server && (
          <Section icon={Server} title="Raggiunta da" hint="tunnel, produzione e condivisione sono del server">
            <p className="text-sm">
              <span className="font-medium">{server.name}</span> ·{" "}
              <span className="text-zinc-500">{server.ssh ? `${server.ssh.user}@${server.ssh.host}${server.ssh.port !== 22 ? `:${server.ssh.port}` : ""} (SSH)` : "questo computer, senza tunnel"}</span>
              {server.production && <span className="ml-2 rounded bg-red-600 px-1 text-[10px] font-bold text-white">PROD</span>}
              {server.share && <span className="ml-2 rounded bg-sky-600 px-1 text-[10px] font-bold text-white">TEAM</span>}
            </p>
            {server.ssh && c.kind !== "sqlite" && c.kind !== "s3" && c.kind !== "mqtt" && c.kind !== "influx" && !isDesktop(c.kind) && !isWeb(c.kind) && (
              <ResourceAppField server={server} value={c.appPath} onChange={(v) => set("appPath", v)} />
            )}
            {server.share && c.kind === "sqlite" && <p className="mt-2 text-xs text-zinc-500">I file SQLite sono locali: questa risorsa non viene condivisa con il team.</p>}
          </Section>
        )}

            {/* Wide screens: notes fill the left column under the general settings. */}
            <div className="hidden xl:block">{notes}</div>
          </div>
          <div className="flex flex-col gap-4">
        {c.kind === "s3" && (
          <Section icon={Database} title="S3" hint="AWS o compatibile (MinIO, Wasabi, Backblaze, Cloudflare R2…)">
            <div className="grid grid-cols-6 gap-3">
              <div className="col-span-4">
                <label className="label">Endpoint {c.ssh ? "(visto dal server SSH)" : ""}</label>
                <input
                  className="field font-mono"
                  value={c.s3?.endpoint ?? ""}
                  onChange={(e) => setS3({ endpoint: e.target.value.trim() })}
                  placeholder="vuoto = AWS"
                  title="Vuoto per AWS (dalla regione); altrimenti l'indirizzo del servizio, es. https://minio.example.com:9000"
                />
              </div>
              <div className="col-span-2">
                <label className="label">Regione</label>
                <input className="field font-mono" value={c.s3?.region ?? ""} onChange={(e) => setS3({ region: e.target.value.trim() })} placeholder="eu-south-1" />
              </div>
              <div className="col-span-3">
                <label className="label">Bucket (opzionale)</label>
                <input className="field font-mono" value={c.s3?.bucket ?? ""} onChange={(e) => setS3({ bucket: e.target.value.trim() || null })} placeholder="vuoto = tutti"
                  title="Vuoto: si parte dall'elenco dei bucket dell'account (e «Nuova cartella» lì crea un bucket)" />
              </div>
              <label className="col-span-3 flex cursor-pointer items-center gap-2 self-end pb-2 text-xs">
                <input type="checkbox" checked={!!c.s3?.pathStyle} onChange={(e) => setS3({ pathStyle: e.target.checked })} />
                Indirizzi «path-style» (endpoint/bucket/chiave: MinIO e quasi tutti i compatibili)
              </label>
              <div className="col-span-3">
                <label className="label">Access key ID</label>
                <input className="field font-mono" value={c.username} onChange={(e) => set("username", e.target.value.trim())} />
              </div>
              <SecretField span="col-span-3" label="Secret access key" stored={stored[0]} value={secrets.dbPassword} onChange={(v) => setSecrets((s) => ({ ...s, dbPassword: v }))} />
            </div>
          </Section>
        )}

        {!isFiles(c.kind) && (
        <Section icon={isDesktop(c.kind) ? MonitorPlay : isWeb(c.kind) ? Workflow : Database} title={c.kind === "nodered" ? "Node-RED" : c.kind === "redis" ? "Redis" : c.kind === "sqlite" ? "File" : c.kind === "mqtt" ? "Broker MQTT" : c.kind === "influx" ? "InfluxDB" : c.kind === "rdp" ? "Desktop remoto" : c.kind === "vnc" ? "Schermo VNC" : "Database"}>
          {canEnv && (
            <div className="-mt-1 mb-3 flex items-center gap-2 text-xs">
              <button type="button" className="btn px-2 py-0.5 text-xs" onClick={(e) => void fromEnv(e)} title={`Legge ${envApp}/.env sul server e compila host, porta, utente, database e password`}>
                <FileSearch className="size-3.5" /> Compila dal .env
              </button>
              {envNote && <span className="text-zinc-500">{envNote}</span>}
            </div>
          )}
          {envMenu && <ContextMenu {...envMenu} onClose={() => setEnvMenu(null)} />}
          <div className="grid grid-cols-6 gap-3">
            {c.kind === "sqlite" ? (
              <div className="col-span-6">
                <label className="label">File SQLite</label>
                <input className="field font-mono" value={c.sqlitePath ?? ""} onChange={(e) => set("sqlitePath", e.target.value)} placeholder="/percorso/db.sqlite" />
              </div>
            ) : (
              <>
                <div className="col-span-4">
                  <label className="label">{isDesktop(c.kind) ? "Device" : "Host"} {c.ssh ? "(visto dal server SSH)" : ""}</label>
                  <input className="field" value={c.host} onChange={(e) => set("host", e.target.value)} placeholder="127.0.0.1" />
                </div>
                <div className="col-span-2">
                  <label className="label">Porta</label>
                  <input className="field" type="number" value={c.port} onChange={(e) => set("port", Number(e.target.value))} />
                </div>
                {c.kind === "influx" ? (
                  <>
                    <div className="col-span-2">
                      <label className="label">Organizzazione</label>
                      <input className="field" value={ix.org} onChange={(e) => setInflux({ org: e.target.value.trim() })} placeholder="vuoto = l'unica del token" title="Il nome dell'organizzazione InfluxDB (INFLUX_ORG nel .env). Vuoto: quella del token, se ne vede una sola." />
                    </div>
                    <SecretField span="col-span-4" label="Token API (meglio di sola lettura)" stored={stored[0]} value={secrets.dbPassword} onChange={(v) => setSecrets((s) => ({ ...s, dbPassword: v }))} />
                    <label className="col-span-3 flex cursor-pointer items-center gap-2 text-xs">
                      <input type="checkbox" checked={ix.https} onChange={(e) => setInflux({ https: e.target.checked })} /> HTTPS
                    </label>
                    {ix.https && (
                      <label className="col-span-3 flex cursor-pointer items-center gap-2 text-xs" title="Per i certificati autofirmati: la connessione resta cifrata ma il server non viene verificato">
                        <input type="checkbox" checked={ix.tlsInsecure} onChange={(e) => setInflux({ tlsInsecure: e.target.checked })} /> Accetta qualunque certificato
                      </label>
                    )}
                    <p className="col-span-6 text-xs text-zinc-500">
                      Skipper legge soltanto: blocca le query che scrivono (to(), pacchetti come http o sql). Per sicurezza usa comunque un token con il solo permesso di lettura dei bucket.
                    </p>
                  </>
                ) : (
                  <>
                    <div className="col-span-2">
                      <label className="label">Utente{c.kind === "redis" ? " (ACL, opzionale)" : c.kind === "mqtt" || c.kind === "vnc" ? " (opzionale)" : c.kind === "nodered" ? " (se c'è il login)" : ""}</label>
                      <input className="field" value={c.username} onChange={(e) => set("username", e.target.value)} />
                    </div>
                    <SecretField label="Password" stored={stored[0]} value={secrets.dbPassword} onChange={(v) => setSecrets((s) => ({ ...s, dbPassword: v }))} />
                  </>
                )}
                {c.kind === "influx" ? null : c.kind === "nodered" ? (
                  <>
                    {c.ssh && (
                      <div className="col-span-2">
                        <label className="label">Porta su questo computer</label>
                        <input
                          className="field"
                          type="number"
                          value={nr.localPort || ""}
                          placeholder="automatica"
                          onChange={(e) => setNodeRed({ localPort: Number(e.target.value) || 0 })}
                          title="L'editor si apre su 127.0.0.1 e questa porta, sempre la stessa così ricorda l'accesso. Vuoto: la prima libera da 11880, scelta al salvataggio."
                        />
                      </div>
                    )}
                    <div className="col-span-2">
                      <label className="label">Percorso dell'editor</label>
                      <input className="field font-mono" value={nr.path} onChange={(e) => setNodeRed({ path: e.target.value.trim() })} placeholder="/" title="httpAdminRoot di settings.js, se non è / (per esempio /admin)" />
                    </div>
                    <label className="col-span-2 flex cursor-pointer items-center gap-2 self-end pb-2 text-xs">
                      <input type="checkbox" checked={nr.https} onChange={(e) => setNodeRed({ https: e.target.checked })} /> HTTPS
                    </label>
                    <label
                      className={`col-span-6 flex items-center gap-2 text-xs ${c.production ? "text-zinc-400" : "cursor-pointer"}`}
                      title={c.production ? "Non in produzione: qui gli agenti chiedono sempre l'approvazione" : "Per un Node-RED dove si costruisce e si prova: gli agenti pubblicano modifiche, avviano inject e lanciano i test senza chiederti l'approvazione. Ogni modifica resta tra le Copie dei flussi. L'installazione dei moduli chiede sempre."}
                    >
                      <input type="checkbox" disabled={c.production} checked={!!nr.sandbox && !c.production} onChange={(e) => setNodeRed({ sandbox: e.target.checked })} /> Node-RED di prova: gli agenti modificano e provano i flussi senza chiedere
                    </label>
                    {c.ssh && (
                      <div className="col-span-6">
                        <label className="label">Servizio sul server (log e Riavvia)</label>
                        <div className="flex gap-2">
                          <select
                            className="field w-40"
                            value={nr.service?.kind ?? ""}
                            onChange={(e) => setNodeRed({ service: e.target.value ? { kind: e.target.value as "systemd" | "docker", name: nr.service?.name ?? "" } : null })}
                            title="Vuoto: Skipper lo cerca da solo quando apri l'editor (solo per il Node-RED del server stesso)"
                          >
                            <option value="">automatico</option>
                            <option value="systemd">systemd</option>
                            <option value="docker">Docker</option>
                          </select>
                          {nr.service && (
                            <input className="field flex-1 font-mono" value={nr.service.name} onChange={(e) => setNodeRed({ service: { ...nr.service!, name: e.target.value.trim() } })} placeholder={nr.service.kind === "docker" ? "nome del container" : "nodered.service"} />
                          )}
                          <button
                            type="button"
                            className="btn"
                            disabled={!c.serverId}
                            onClick={() =>
                              void noderedApi.detectService(c.serverId, c.port).then(
                                (s) => (s ? setNodeRed({ service: s }) : notify("Nessun servizio di Node-RED trovato sul server (systemd o Docker)", "info")),
                                (e) => notify(toAppError(e).message, "err"),
                              )
                            }
                            title="Cerca sul server l'unità systemd o il container Docker di Node-RED"
                          >
                            Rileva
                          </button>
                        </div>
                      </div>
                    )}
                    <p className="col-span-6 text-xs text-zinc-500">
                      {c.ssh ? "127.0.0.1 e 1880 sono il Node-RED del server stesso; per un altro device scrivi il suo indirizzo, come lo vede il server." : "L'indirizzo di Node-RED, raggiungibile da questo computer."} Utente e password servono solo se Node-RED chiede l'accesso (adminAuth): «Prova» te lo dice.
                    </p>
                  </>
                ) : isDesktop(c.kind) ? (
                  <p className="col-span-6 text-xs text-zinc-500">
                    {c.ssh ? "127.0.0.1 è lo schermo del server stesso; per un PC o un pannello della rete del cliente scrivi il suo indirizzo, come lo vede il server." : "L'indirizzo del device, raggiungibile da questo computer (per esempio con NetBird)."}{" "}
                    {c.kind === "rdp"
                      ? `Lo schermo si vede dentro Skipper${c.ssh ? ", passando per la connessione SSH" : ""}, con file e appunti da e verso il PC. L'utente può essere anche DOMINIO\\utente.`
                      : "Lo schermo si vede dentro Skipper. Molti pannelli chiedono solo la password: lascia vuoto l'utente."}{" "}
                    <button type="button" className="text-sky-600 hover:underline" onClick={() => showGuide("desktop-remoto")}>
                      Guida passo passo
                    </button>
                  </p>
                ) : c.kind === "mqtt" ? (
                  <div className="col-span-2">
                    <label className="label">Protocollo</label>
                    <select className="field" value={mq.version} onChange={(e) => setMqtt({ version: Number(e.target.value) as 3 | 5 })}>
                      <option value={5}>MQTT 5</option>
                      <option value={3}>MQTT 3.1.1</option>
                    </select>
                  </div>
                ) : c.kind === "redis" ? (
                  <div className="col-span-2">
                    <label className="label">DB iniziale</label>
                    <input className="field" type="number" min={0} value={c.redisDb ?? 0} onChange={(e) => set("redisDb", Number(e.target.value))} />
                  </div>
                ) : (
                  <div className="col-span-2">
                    <label className="label">{c.kind === "oracle" ? "Service name" : `Database ${c.kind === "postgres" ? "" : "(opzionale)"}`}</label>
                    <input
                      className="field"
                      value={c.database ?? ""}
                      onChange={(e) => set("database", e.target.value)}
                      placeholder={c.kind === "mssql" ? "predefinito del login" : c.kind === "oracle" ? "es. ORCLPDB1" : undefined}
                      title={
                        c.kind === "mssql"
                          ? "Una connessione SQL Server lavora su un solo database: vuoto = il database predefinito del login"
                          : c.kind === "oracle"
                            ? "Il service name del database (per un PDB di solito il suo nome, es. ORCLPDB1)"
                            : undefined
                      }
                    />
                  </div>
                )}
                {(c.kind === "mysql" || c.kind === "postgres") && !c.ssh && !LOCAL_HOSTS.includes(c.host.trim().toLowerCase()) && (
                  <label
                    className="col-span-6 flex cursor-pointer items-center gap-2 text-xs"
                    title="Senza SSH Skipper controlla il certificato TLS del database (nome del server e autorità che l'ha firmato), così nessuno in mezzo può fingersi il server. Spunta solo per un server con un certificato autofirmato o senza TLS, su una rete di cui ti fidi."
                  >
                    <input type="checkbox" checked={c.tlsInsecure !== false} onChange={(e) => set("tlsInsecure", e.target.checked)} /> Non verificare il certificato TLS del database
                  </label>
                )}
              </>
            )}
          </div>
        </Section>
        )}
        {c.kind === "mqtt" && <MqttSection o={mq} set={setMqtt} />}
          </div>
        </div>

        {/* Narrow screens: notes last, after the connection details. */}
        <div className="xl:hidden">{notes}</div>

        {test && (
          <div
            ref={resultRef}
            className={`flex scroll-mb-20 items-start gap-2 rounded-md p-3 select-text ${
              test.ok ? "bg-emerald-50 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300" : "bg-red-50 text-red-800 dark:bg-red-950 dark:text-red-300"
            }`}
          >
            {test.ok ? <CheckCircle2 className="mt-0.5 size-4 shrink-0" /> : <XCircle className="mt-0.5 size-4 shrink-0" />}
            <span className="whitespace-pre-wrap">{test.ok ? `${test.r.serverVersion} — ${test.r.latencyMs} ms${test.r.viaSsh ? " via SSH" : ""}` : test.msg}</span>
          </div>
        )}
      </div>

      {/* Actions stay visible while scrolling the form. */}
      <div className="sticky bottom-0 mt-4 border-t border-zinc-200 bg-zinc-50/90 backdrop-blur dark:border-zinc-800 dark:bg-zinc-950/90">
        <div className="mx-auto flex max-w-3xl items-center gap-2 px-6 py-3 xl:max-w-6xl">
          <button className="btn shrink-0 whitespace-nowrap" onClick={cancel} disabled={busy === "save"}>
            Annulla
          </button>
          <div className="mx-1 h-5 border-l border-zinc-300 dark:border-zinc-700" />
          <button className="btn shrink-0 whitespace-nowrap" onClick={runTest} disabled={!!busy}>
            {busy === "test" ? <Loader2 className="size-4 animate-spin" /> : <Plug className="size-4" />} Test connessione
          </button>
          <button className="btn btn-primary shrink-0 whitespace-nowrap" onClick={save} disabled={!!busy}>
            {busy === "save" ? <Loader2 className="size-4 animate-spin" /> : <Save className="size-4" />} Salva
          </button>
          {test && (
            <button
              type="button"
              className={`flex min-w-0 items-center gap-1.5 truncate rounded-md px-2 py-1 text-xs font-medium ${
                test.ok ? "text-emerald-700 dark:text-emerald-400" : "text-red-700 dark:text-red-400"
              }`}
              onClick={() => resultRef.current?.scrollIntoView({ behavior: "smooth", block: "nearest" })}
              title="Mostra i dettagli"
            >
              {test.ok ? <CheckCircle2 className="size-4 shrink-0" /> : <XCircle className="size-4 shrink-0" />}
              <span className="truncate">{test.ok ? `Connessione riuscita · ${test.r.latencyMs} ms` : `${test.save ? "Salvataggio" : "Connessione"} non riuscit${test.save ? "o" : "a"}`}</span>
            </button>
          )}
          <div className="flex-1" />
          {c.id && (
            <button className="btn btn-danger shrink-0 whitespace-nowrap" onClick={remove} title="Elimina questa risorsa (il server resta)">
              <Trash2 className="size-4" /> Elimina
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

export function Section({ icon: Icon, title, hint, children }: { icon: typeof Tag; title: ReactNode; hint?: string; children?: ReactNode }) {
  return (
    <section className="rounded-lg border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/40">
      <h2 className={`flex items-center gap-2 font-semibold ${children ? "mb-3" : ""}`}>
        <Icon className="size-4 text-zinc-400" />
        {title}
        {hint && <span className="text-xs font-normal text-zinc-500">· {hint}</span>}
      </h2>
      {children}
    </section>
  );
}

/** MQTT options: client id, session, TLS and certificates, last will. */
function MqttSection({ o, set }: { o: MqttOptions; set: (p: Partial<MqttOptions>) => void }) {
  const will = o.lastWill;
  const setWill = (p: Partial<NonNullable<MqttOptions["lastWill"]>>) => set({ lastWill: { ...(will ?? { topic: "", payload: "", qos: 0, retain: false }), ...p } });
  const pem = (label: string, value: string, key: "caPem" | "clientCertPem" | "clientKeyPem", placeholder: string) => (
    <div className="col-span-6">
      <label className="label">{label}</label>
      <textarea className="field h-20 font-mono text-[11px]" value={value} onChange={(e) => set({ [key]: e.target.value } as Partial<MqttOptions>)} placeholder={placeholder} spellCheck={false} />
    </div>
  );
  return (
    <Section icon={Lock} title="Opzioni MQTT">
      <div className="grid grid-cols-6 gap-3">
        <div className="col-span-3">
          <label className="label">Client ID</label>
          <input className="field font-mono" value={o.clientId} onChange={(e) => set({ clientId: e.target.value })} placeholder="vuoto = skipper-xxxxxxxx" title="Vuoto: un id casuale a ogni connessione, così due finestre non si scollegano a vicenda" />
        </div>
        <div className="col-span-1">
          <label className="label">Keepalive (s)</label>
          <input className="field" type="number" min={5} value={o.keepalive} onChange={(e) => set({ keepalive: Number(e.target.value) || 60 })} />
        </div>
        <label className="col-span-2 flex cursor-pointer items-center gap-2 self-end pb-2 text-xs" title="Tolto: il broker ricorda le sottoscrizioni e conserva i messaggi QoS 1/2 arrivati mentre eri scollegato (serve un Client ID fisso)">
          <input type="checkbox" checked={o.cleanSession} onChange={(e) => set({ cleanSession: e.target.checked })} /> Sessione pulita
        </label>
        <label className="col-span-3 flex cursor-pointer items-center gap-2 text-xs">
          <input type="checkbox" checked={o.tls} onChange={(e) => set({ tls: e.target.checked })} /> TLS (mqtts, di solito porta 8883)
        </label>
        {o.tls && (
          <label className="col-span-3 flex cursor-pointer items-center gap-2 text-xs" title="Cifra senza verificare il certificato: per broker con certificato autofirmato">
            <input type="checkbox" checked={o.tlsInsecure} onChange={(e) => set({ tlsInsecure: e.target.checked })} /> Accetta qualunque certificato
          </label>
        )}
        {o.tls && !o.tlsInsecure && pem("Certificato CA (PEM, opzionale: vuoto = autorità di sistema)", o.caPem, "caPem", "-----BEGIN CERTIFICATE-----")}
        {o.tls && pem("Certificato client (PEM, opzionale)", o.clientCertPem, "clientCertPem", "-----BEGIN CERTIFICATE-----")}
        {o.tls && o.clientCertPem.trim() && pem("Chiave privata del certificato client (PEM)", o.clientKeyPem, "clientKeyPem", "-----BEGIN PRIVATE KEY-----")}
        <div className="col-span-6 border-t border-zinc-200 pt-3 dark:border-zinc-800">
          <label className="flex cursor-pointer items-center gap-2 text-xs" title="Messaggio che il broker pubblica se Skipper si scollega senza salutare">
            <input type="checkbox" checked={!!will} onChange={(e) => set({ lastWill: e.target.checked ? { topic: "", payload: "", qos: 0, retain: false } : null })} /> Last will
          </label>
        </div>
        {will && (
          <>
            <div className="col-span-3">
              <label className="label">Topic</label>
              <input className="field font-mono" value={will.topic} onChange={(e) => setWill({ topic: e.target.value })} placeholder="connector/stato" />
            </div>
            <div className="col-span-1">
              <label className="label">QoS</label>
              <select className="field" value={will.qos} onChange={(e) => setWill({ qos: Number(e.target.value) })}>
                <option value={0}>0</option>
                <option value={1}>1</option>
                <option value={2}>2</option>
              </select>
            </div>
            <label className="col-span-2 flex cursor-pointer items-center gap-2 self-end pb-2 text-xs">
              <input type="checkbox" checked={will.retain} onChange={(e) => setWill({ retain: e.target.checked })} /> Retain
            </label>
            <div className="col-span-6">
              <label className="label">Payload</label>
              <input className="field font-mono" value={will.payload} onChange={(e) => setWill({ payload: e.target.value })} placeholder="offline" />
            </div>
          </>
        )}
      </div>
    </Section>
  );
}

/** The Laravel app of a resource: one of the server's (the default one = inherited), or another folder. */
function ResourceAppField({ server, value, onChange }: { server: ServerConfig; value: string | null | undefined; onChange: (v: string | null) => void }) {
  const apps = laravelApps(server, []);
  const v = value?.trim() ? normAppPath(value) : "";
  const known = !v || apps.some((a) => a.path === v);
  const [other, setOther] = useState(!known);
  const sel = other || !known ? "*" : v && v !== apps[0]?.path ? v : "";
  return (
    <div className="mt-3">
      <label className="label">App Laravel di questa risorsa (code, migrazioni, .env)</label>
      <div className="flex gap-2">
        <select
          className="field w-auto"
          value={sel}
          onChange={(e) => {
            const x = e.target.value;
            setOther(x === "*");
            if (x !== "*") onChange(x || null);
          }}>
          <option value="">{apps[0] ? `${apps[0].name} (quella del server: ${apps[0].path})` : "quella del server (nessuna)"}</option>
          {apps.slice(1).map((a) => (
            <option key={a.path} value={a.path}>
              {a.name} ({a.path})
            </option>
          ))}
          <option value="*">Altro percorso…</option>
        </select>
        {sel === "*" && <input className="field font-mono" value={value ?? ""} onChange={(e) => onChange(e.target.value || null)} placeholder="/var/www/altra-app" autoFocus />}
      </div>
    </div>
  );
}
