/** Form of a server: the SSH tunnel (entered once), customer, production, team sharing. */
import { Bot, CheckCircle2, Fingerprint, Flame, FolderCog, KeyRound, Loader2, Plug, Save, ShieldAlert, Tag, Trash2, Users, XCircle } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, formatWhen, sinlogApi, toAppError, withHostKeyPrompt, type ConnectionConfig, type ServerConfig, type SshAuth, type TestResult } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { HelpButton } from "../help/HelpButton";
import { syncTeam, useTeam } from "../team/team";
import { COLORS, SecretField, Section } from "../connections/ConnectionForm";
import { appNameFromPath, normAppPath } from "../laravel/apps";

/** The apps of the form as saved: no empty rows, no repeats of the default one; without a default, the first becomes it. */
export function cleanApps(s: ServerConfig): ServerConfig {
  let appPath = s.appPath?.trim() ? normAppPath(s.appPath) : null;
  let apps = (s.apps ?? []).map((a) => ({ name: a.name.trim(), path: a.path.trim() ? normAppPath(a.path) : "" })).filter((a) => a.path);
  if (!appPath && apps.length) [appPath, apps] = [apps[0].path, apps.slice(1)];
  apps = apps.filter((a, i) => a.path !== appPath && apps.findIndex((b) => b.path === a.path) === i);
  return { ...s, appPath, apps };
}

interface Props {
  initial: ServerConfig;
  groups: string[];
  /** Its resources (for the delete confirmation and the SQLite note). */
  resources: ConnectionConfig[];
  onSaved: (s: ServerConfig, isNew: boolean) => void;
  onDeleted: (id: string) => void;
  onCancel: () => void;
  /** «Duplica»: id of the original server, whose SSH secret is reused. */
  copyFrom?: string;
  /** Opened to switch something on: «brave» scrolls to Modalità brave, «agents» to Accesso degli agenti, and highlights it. */
  focus?: "brave" | "agents";
}

const NEW_SSH = { host: "", port: 22, user: "", auth: { type: "agent" } as SshAuth };

export function ServerForm({ initial, groups, resources, onSaved, onDeleted, onCancel, copyFrom, focus }: Props) {
  const [s, setS] = useState<ServerConfig>(initial);
  const team = useTeam();
  const joined = !!team.status?.joined;
  // undefined = keep, "" = remove.
  const [secret, setSecret] = useState<string | undefined>(undefined);
  const [stored, setStored] = useState(false);
  const [busy, setBusy] = useState<"test" | "save" | null>(null);
  const [test, setTest] = useState<{ ok: true; r: TestResult } | { ok: false; msg: string; save?: boolean } | null>(null);
  const resultRef = useRef<HTMLDivElement>(null);
  const braveRef = useRef<HTMLLabelElement>(null);
  const agentsRef = useRef<HTMLLabelElement>(null);
  const [flash, setFlash] = useState(false);
  useEffect(() => {
    if (!focus) return;
    (focus === "brave" ? braveRef : agentsRef).current?.scrollIntoView({ behavior: "smooth", block: "center" });
    setFlash(true);
    const t = window.setTimeout(() => setFlash(false), 2500);
    return () => window.clearTimeout(t);
  }, [focus, initial.id]);
  useEffect(() => {
    if (test) resultRef.current?.scrollIntoView({ behavior: "smooth", block: "nearest" });
  }, [test]);
  useEffect(() => {
    setS(initial);
    setSecret(undefined);
    setTest(null);
    const from = initial.id || copyFrom;
    if (from) api.hasSecrets(from).then(([, ssh]) => setStored(ssh)).catch(() => {});
    else setStored(false);
  }, [initial, copyFrom]);

  const set = <K extends keyof ServerConfig>(k: K, v: ServerConfig[K]) => setS((p) => ({ ...p, [k]: v }));
  const setSsh = (patch: Partial<NonNullable<ServerConfig["ssh"]>>) => setS((p) => ({ ...p, ssh: p.ssh ? { ...p.ssh, ...patch } : null }));
  const baseRev = initial.share?.remoteRev ?? "";
  const dupFrom = copyFrom && !initial.id ? copyFrom : undefined;

  const runTest = async () => {
    setBusy("test");
    setTest(null);
    try {
      setTest({ ok: true, r: await withHostKeyPrompt(() => api.testServer(s, secret, dupFrom)) });
    } catch (e) {
      setTest({ ok: false, msg: toAppError(e).message });
    } finally {
      setBusy(null);
    }
  };

  const resolveConflict = async (e: unknown, retry: () => Promise<void>) => {
    const err = toAppError(e);
    if (err.kind !== "teamConflict") throw e;
    const overwrite = await confirmDialog({
      title: err.deleted ? "Rimosso dal team" : "Modificato da un collega",
      body: `${err.message}\n\n${err.deleted ? "Vuoi condividerlo di nuovo con la tua versione?" : "Sovrascrivere con la tua versione? Altrimenti le tue modifiche vengono scartate e si carica quella del team."}`,
      confirmLabel: err.deleted ? "Condividi di nuovo" : "Sovrascrivi",
      danger: !err.deleted,
    });
    if (overwrite) return retry();
    await syncTeam();
    onCancel();
  };

  const save = async () => {
    if (initial.share && !s.share) {
      const ok = await confirmDialog({
        title: "Togliere la condivisione?",
        body: "Il server e le sue risorse vengono rimossi dall'archivio del team: i colleghi non li vedranno più. Su questo computer restano privati.",
        confirmLabel: "Togli dal team",
        danger: true,
      });
      if (!ok) return;
    }
    setBusy("save");
    const done = (r: ServerConfig) => onSaved(r, !initial.id);
    const clean = cleanApps(s);
    try {
      try {
        done(await withHostKeyPrompt(() => api.saveServer(clean, secret, dupFrom, baseRev)));
      } catch (e) {
        await resolveConflict(e, async () => done(await api.saveServer(clean, secret, dupFrom, baseRev, true)));
      }
    } catch (e) {
      setTest({ ok: false, msg: toAppError(e).message, save: true });
    } finally {
      setBusy(null);
    }
  };

  const dirty = JSON.stringify(s) !== JSON.stringify(initial) || secret !== undefined;
  const cancel = async () => {
    if (dirty && !(await confirmDialog({ title: "Uscire senza salvare?", body: "Le modifiche non salvate andranno perse.", confirmLabel: "Esci senza salvare", danger: true }))) return;
    onCancel();
  };

  const remove = async () => {
    const n = resources.length;
    const ok = await confirmDialog({
      title: `Eliminare il server "${s.name}"?`,
      body: `${n ? `Verranno eliminate anche le sue ${n === 1 ? "risorsa" : `${n} risorse`} (${resources.map((r) => r.name).join(", ")}) e le password salvate nel Portachiavi.` : "Il server e la password SSH salvata verranno rimossi."}${initial.share ? "\n\nÈ condiviso con il team: sparirà anche per tutti i colleghi." : ""}`,
      confirmLabel: initial.share ? "Elimina per tutti" : "Elimina",
      danger: true,
    });
    if (!ok) return;
    try {
      try {
        await withHostKeyPrompt(() => api.deleteServer(s.id, baseRev));
      } catch (e) {
        const err = toAppError(e);
        if (err.kind !== "teamConflict") throw e;
        const again = await confirmDialog({ title: "Modificato da un collega", body: `${err.message}\n\nEliminarlo comunque per tutti?`, confirmLabel: "Elimina comunque", danger: true });
        if (!again) return;
        await api.deleteServer(s.id, baseRev, true);
      }
      onDeleted(s.id);
    } catch (e) {
      setTest({ ok: false, msg: toAppError(e).message, save: true });
    }
  };

  const sshAuth = s.ssh?.auth.type ?? "agent";

  return (
    <div className="flex h-full flex-col overflow-y-auto">
      <div className="mx-auto flex w-full max-w-3xl flex-1 flex-col gap-4 p-6 pb-0 xl:max-w-6xl">
        <header className="flex items-center gap-3">
          <h1 className="text-lg font-semibold">{s.id ? `Server: ${initial.name}` : copyFrom ? "Duplica server" : "Nuovo server"}</h1>
          {s.production && <span className="rounded bg-red-600 px-1.5 text-[11px] font-bold text-white">PRODUZIONE</span>}
          {s.share && (
            <span className="flex items-center gap-1 rounded bg-sky-600 px-1.5 text-[11px] font-bold text-white">
              <Users className="size-3" /> TEAM
            </span>
          )}
          <div className="flex-1" />
          <HelpButton topic="connessioni" />
        </header>
        {!s.id && <p className="-mt-2 text-sm text-zinc-500">Prima il server (il tunnel SSH, una volta sola), poi i database, Redis e S3 che si raggiungono da lì.</p>}

        <div className="grid items-start gap-4 xl:grid-cols-2">
          <div className="flex flex-col gap-4">
            <Section icon={Tag} title="Generale">
              <div className="grid grid-cols-6 gap-3">
                <div className="col-span-3">
                  <label className="label">Nome</label>
                  <input className="field" value={s.name} onChange={(e) => set("name", e.target.value)} placeholder="Acme prod" autoFocus={!s.id} />
                </div>
                <div className="col-span-3">
                  <label className="label">Workspace</label>
                  <input className="field" list="groups" value={s.group} onChange={(e) => set("group", e.target.value)} />
                  <datalist id="groups">
                    {groups.map((g) => (
                      <option key={g} value={g} />
                    ))}
                  </datalist>
                </div>
                <div className="col-span-6">
                  <label className="label">Tag (separati da virgola)</label>
                  <input
                    className="field"
                    value={s.tags.join(", ")}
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
                <div className="col-span-6 flex items-center gap-3">
                  <span className="text-xs font-medium text-zinc-500 dark:text-zinc-400">Colore nella barra laterale</span>
                  <div className="flex flex-wrap items-center gap-2">
                    {COLORS.map((col) => (
                      <button
                        key={col}
                        type="button"
                        className={`size-6 rounded-full ring-offset-2 ring-offset-white transition dark:ring-offset-zinc-900 ${s.color === col ? "ring-2 ring-sky-500" : "hover:scale-110"}`}
                        style={{ background: col }}
                        onClick={() => set("color", s.color === col ? null : col)}
                        title={s.color === col ? "Rimuovi colore" : "Colore nella barra laterale"}
                      />
                    ))}
                  </div>
                </div>
                <div className="col-span-6">
                  <label className="label">Note</label>
                  <textarea className="field h-24 resize-y" value={s.notes} onChange={(e) => set("notes", e.target.value)} placeholder="Accessi, referenti, particolarità del cliente… (Markdown)" />
                </div>
              </div>
            </Section>

            <Section icon={ShieldAlert} title="Sicurezza e condivisione">
              <div className="grid grid-cols-6 gap-3">
                <label className={`col-span-6 flex cursor-pointer items-start gap-2.5 rounded-md border p-2.5 ${s.production ? "border-red-400 bg-red-50 dark:border-red-800 dark:bg-red-950/40" : "border-zinc-200 dark:border-zinc-800"}`}>
                  <input type="checkbox" className="mt-0.5" checked={s.production} onChange={(e) => set("production", e.target.checked)} />
                  <span>
                    <span className={`flex items-center gap-1.5 font-semibold ${s.production ? "text-red-700 dark:text-red-400" : ""}`}>
                      <ShieldAlert className="size-4" /> Server di produzione
                    </span>
                    <span className="mt-0.5 block text-xs text-zinc-500">Vale per tutte le sue risorse e per File e Terminale: bordo rosso, badge PRODUZIONE, conferme rinforzate e registro produzione.</span>
                  </span>
                </label>
                <label className={`col-span-6 flex items-start gap-2.5 rounded-md border p-2.5 ${s.share ? "border-sky-400 bg-sky-50 dark:border-sky-800 dark:bg-sky-950/40" : "border-zinc-200 dark:border-zinc-800"} ${joined || s.share ? "cursor-pointer" : "opacity-60"}`}>
                  <input type="checkbox" className="mt-0.5" checked={!!s.share} disabled={!s.share && !joined} onChange={(e) => set("share", e.target.checked ? (initial.share ?? {}) : null)} />
                  <span>
                    <span className={`flex items-center gap-1.5 font-semibold ${s.share ? "text-sky-700 dark:text-sky-400" : ""}`}>
                      <Users className="size-4" /> Condiviso con il team
                    </span>
                    <span className="mt-0.5 block text-xs text-zinc-500">
                      {!joined && !s.share
                        ? "Collega prima questo computer al team: «Team» in fondo alla barra laterale."
                        : "I colleghi vedono il server e tutte le sue risorse, password incluse (cifrate con la passphrase del team). La chiave SSH e la sua passphrase restano personali; i file SQLite non vengono condivisi."}
                    </span>
                    {initial.share?.updatedBy && (
                      <span className="mt-0.5 block text-xs text-zinc-500">
                        Ultima modifica: {initial.share.updatedBy}, {formatWhen(initial.share.updatedAt)}
                      </span>
                    )}
                  </span>
                </label>
              </div>
            </Section>
          </div>

          <div className="flex flex-col gap-4">
            <Section icon={KeyRound} title="Dove si trova" hint="le risorse vengono raggiunte da qui">
              <div className="mb-3 flex gap-4 text-sm">
                <label className="flex cursor-pointer items-center gap-2">
                  <input type="radio" checked={!!s.ssh} onChange={() => set("ssh", s.ssh ?? NEW_SSH)} /> Server remoto (tunnel SSH)
                </label>
                <label className="flex cursor-pointer items-center gap-2">
                  <input type="radio" checked={!s.ssh} onChange={() => set("ssh", null)} /> Questo computer (es. Docker di sviluppo)
                </label>
              </div>
              {s.ssh ? (
                <div className="grid grid-cols-6 gap-3">
                  <div className="col-span-3">
                    <label className="label">Host SSH</label>
                    <input className="field" value={s.ssh.host} onChange={(e) => setSsh({ host: e.target.value })} placeholder="app-prod" />
                  </div>
                  <div className="col-span-1">
                    <label className="label">Porta</label>
                    <input className="field" type="number" value={s.ssh.port} onChange={(e) => setSsh({ port: Number(e.target.value) })} />
                  </div>
                  <div className="col-span-2">
                    <label className="label">Utente</label>
                    <input className="field" value={s.ssh.user} onChange={(e) => setSsh({ user: e.target.value })} placeholder="utente" />
                  </div>
                  <div className="col-span-2">
                    <label className="label">Autenticazione</label>
                    <select
                      className="field"
                      value={sshAuth}
                      onChange={(e) => {
                        const t = e.target.value;
                        const auth: SshAuth = t === "key" ? { type: "key", path: "~/.ssh/id_ed25519" } : t === "password" ? { type: "password" } : { type: "agent" };
                        setSsh({ auth });
                      }}
                    >
                      <option value="agent">ssh-agent</option>
                      <option value="key">File chiave</option>
                      <option value="password">Password</option>
                    </select>
                  </div>
                  {s.ssh.auth.type === "agent" && <p className="col-span-4 self-end pb-2 text-xs text-zinc-500">Usa le chiavi caricate nell'agent (ssh-add / Portachiavi di macOS).</p>}
                  {s.share && s.ssh.auth.type !== "password" && <p className="col-span-6 -mt-1 text-xs text-sky-700 dark:text-sky-400">Autenticazione personale: non viene condivisa, ogni collega usa la propria chiave.</p>}
                  {s.ssh.auth.type === "key" && (
                    <>
                      <div className="col-span-2">
                        <label className="label">Percorso chiave</label>
                        <input className="field font-mono" value={s.ssh.auth.path} onChange={(e) => setSsh({ auth: { type: "key", path: e.target.value } })} />
                      </div>
                      <SecretField span="col-span-2" label="Passphrase (opzionale)" stored={stored} value={secret} onChange={setSecret} />
                    </>
                  )}
                  {s.ssh.auth.type === "password" && <SecretField span="col-span-4" label="Password SSH" stored={stored} value={secret} onChange={setSecret} />}
                  <label className="col-span-6 flex cursor-pointer items-start gap-2 text-sm">
                    <span className="flex h-5 shrink-0 items-center">
                      <input type="checkbox" checked={!!s.forwardAgent} onChange={(e) => set("forwardAgent", e.target.checked)} />
                    </span>
                    <span>
                      Inoltra l'agente SSH di questo Mac (git push e pull con la tua chiave) <HelpButton className="-my-1 align-middle" topic="connessioni#inoltro-dell-agente-ssh" />
                      <span className="block text-xs text-zinc-500">
                        Solo nel Terminale e nel pannello Git. Mentre sei collegato, chi è root sul server può usare le tue chiavi: attivalo solo sui server di cui ti fidi, come quelli di sviluppo. Solo su questo Mac: non viene condiviso con il team.
                      </span>
                    </span>
                  </label>
                </div>
              ) : (
                <p className="text-sm text-zinc-500">Le risorse si raggiungono direttamente da questo computer (es. 127.0.0.1 per i container Docker). File, Terminale e Host non sono disponibili.</p>
              )}
            </Section>

            {s.ssh && (
              <Section icon={FolderCog} title="App e monitoraggio">
                <div className="grid grid-cols-6 gap-3">
                  <div className="col-span-6">
                    <label className="label">App Laravel (Laravel, Log, agenti; la prima è quella di serie, ogni risorsa sceglie la sua)</label>
                    <div className="space-y-1.5">
                      <div className="flex items-center gap-2">
                        <input className="field w-36 shrink-0 text-sm" value={s.appPath?.trim() ? appNameFromPath(s.appPath) : ""} disabled title="Il nome viene dalla cartella" placeholder="nome" />
                        <input className="field font-mono" value={s.appPath ?? ""} onChange={(e) => set("appPath", e.target.value || null)} placeholder="/var/www/app" aria-label="Percorso dell'app di serie" />
                        <span className="w-7 shrink-0" />
                      </div>
                      {(s.apps ?? []).map((a, i) => (
                        <div key={i} className="flex items-center gap-2">
                          <input className="field w-36 shrink-0 text-sm" value={a.name} onChange={(e) => set("apps", (s.apps ?? []).map((x, j) => (j === i ? { ...x, name: e.target.value } : x)))} placeholder={a.path.trim() ? appNameFromPath(a.path) : "nome"} aria-label="Nome dell'app" />
                          <input className="field font-mono" value={a.path} onChange={(e) => set("apps", (s.apps ?? []).map((x, j) => (j === i ? { ...x, path: e.target.value } : x)))} placeholder="/home/utente/altra-app/current" aria-label="Percorso dell'app" />
                          <button type="button" className="rounded p-1.5 text-zinc-500 hover:bg-zinc-200 hover:text-red-600 dark:hover:bg-zinc-800" onClick={() => set("apps", (s.apps ?? []).filter((_, j) => j !== i))} title="Togli questa app">
                            <Trash2 className="size-4" />
                          </button>
                        </div>
                      ))}
                      <button type="button" className="text-xs text-sky-600 hover:underline" onClick={() => set("apps", [...(s.apps ?? []), { name: "", path: "" }])}>
                        + Aggiungi un'altra app sullo stesso server
                      </button>
                    </div>
                  </div>
                  <div className="col-span-6">
                    <label className="label">Cartella iniziale di «File» (vuoto = percorso app, poi home)</label>
                    <input className="field font-mono" value={s.startPath ?? ""} onChange={(e) => set("startPath", e.target.value || null)} placeholder="/var/www" />
                  </div>
                  <div className="col-span-4">
                    <label className="label">Topic ntfy (separati da virgola: allarmi e brave)</label>
                    <input
                      className="field font-mono"
                      value={(s.ntfyTopics ?? []).join(", ")}
                      onChange={(e) => set("ntfyTopics", e.target.value.split(",").map((t) => t.trim()).filter((t, i, a) => t !== "" || i === a.length - 1))}
                      onBlur={() => set("ntfyTopics", (s.ntfyTopics ?? []).filter((t) => t.trim()))}
                      placeholder="acme-prod-allarmi"
                    />
                  </div>
                  <div className="col-span-2">
                    <label className="label">Peer NetBird (opzionale)</label>
                    <input className="field font-mono" value={s.netbirdPeer ?? ""} onChange={(e) => set("netbirdPeer", e.target.value || null)} placeholder={s.ssh.host || "nome o IP"} />
                  </div>
                  <div className="col-span-6">
                    <label className="label">Domini email del cliente (separati da virgola: le richieste a helpdesk da questi domini sono di questo server)</label>
                    <input
                      className="field font-mono"
                      value={(s.mailDomains ?? []).join(", ")}
                      onChange={(e) => set("mailDomains", e.target.value.split(",").map((t) => t.trim().toLowerCase().replace(/^.*@/, "")).filter((t, i, a) => t !== "" || i === a.length - 1))}
                      onBlur={() => set("mailDomains", (s.mailDomains ?? []).filter((t) => t.trim()))}
                      placeholder="cliente.it"
                    />
                  </div>
                </div>
              </Section>
            )}

            <Section icon={Bot} title="Agenti" hint={s.ssh ? undefined : "serve un server remoto"}>
              <div className="grid grid-cols-6 gap-3">
                <label ref={agentsRef} className={`col-span-6 flex cursor-pointer items-start gap-2.5 rounded-md border p-2.5 transition-shadow ${flash && focus === "agents" ? "ring-2 ring-violet-500 ring-offset-2 dark:ring-offset-zinc-900" : ""} ${s.agents ? "border-violet-400 bg-violet-50 dark:border-violet-800 dark:bg-violet-950/40" : "border-zinc-200 dark:border-zinc-800"} ${s.ssh ? "" : "opacity-60"}`}>
                  <input type="checkbox" className="mt-0.5" checked={!!s.agents} disabled={!s.ssh} onChange={(e) => set("agents", e.target.checked)} />
                  <span>
                    <span className={`flex items-center gap-1.5 font-semibold ${s.agents ? "text-violet-700 dark:text-violet-400" : ""}`}>
                      <Bot className="size-4" /> Accesso degli agenti, in sola lettura
                      <HelpButton topic="agenti" />
                    </span>
                    <span className="mt-0.5 block text-xs text-zinc-500">
                      Gli agenti avviati da Skipper sul server leggono database, Redis, MQTT e InfluxDB attraverso Skipper (MCP), solo mentre Skipper è aperto. Le password restano sul Mac; i dati personali si mascherano in ogni risorsa.
                    </span>
                  </span>
                </label>
                {s.agents && s.ssh && (
                  <div className="col-span-6 -mt-1 flex flex-wrap items-center gap-2 pl-7 text-xs">
                    <label htmlFor="agent-user" className="text-zinc-600 dark:text-zinc-400">
                      Avvia gli agenti come l'utente
                    </label>
                    <input
                      id="agent-user"
                      className="field w-36 py-1 font-mono text-xs"
                      value={s.agentUser ?? ""}
                      onChange={(e) => set("agentUser", e.target.value.trim() || null)}
                      placeholder={s.ssh.user || "utente SSH"}
                    />
                    <span className="text-zinc-500">
                      facoltativo: un utente dedicato (es. <code>agente</code>) con sudo -u senza password, che vede solo quello che gli permetti. <HelpButton topic="agenti#utente-dedicato" />
                    </span>
                  </div>
                )}
                <label ref={braveRef} className={`col-span-6 flex cursor-pointer items-start gap-2.5 rounded-md border p-2.5 transition-shadow ${flash && focus === "brave" ? "ring-2 ring-red-500 ring-offset-2 dark:ring-offset-zinc-900" : ""} ${s.brave ? "border-red-500 bg-red-50 dark:border-red-800 dark:bg-red-950/40" : "border-zinc-200 dark:border-zinc-800"} ${s.ssh && s.agents ? "" : "opacity-60"}`}>
                  <input type="checkbox" className="mt-0.5" checked={!!s.brave} disabled={!s.ssh || (!s.agents && !s.brave)} onChange={(e) => set("brave", e.target.checked)} />
                  <span>
                    <span className={`flex items-center gap-1.5 font-semibold ${s.brave ? "text-red-700 dark:text-red-400" : ""}`}>
                      <Flame className="size-4" /> Modalità brave: sudo senza password a tempo, per le emergenze
                      <HelpButton topic="agenti#modalita-brave" />
                    </span>
                    <span className="mt-0.5 block text-xs text-zinc-500">
                      {s.agents || s.brave
                        ? "Claude Code del Mac è già tra gli agenti con l'accesso degli agenti (ogni comando che non è una lettura va approvato). La Modalità brave aggiunge il pulsante Brave (nel Terminale, nella Panoramica e nel menu del server), che accende sudo senza password con la password sudo e per un tempo limitato. Solo su questo Mac: non viene condivisa con il team."
                        : "Richiede l'accesso degli agenti."}
                    </span>
                  </span>
                </label>
                {s.ssh && initial.id && <SudoSaved serverId={initial.id} user={s.ssh.user} />}
              </div>
            </Section>
          </div>
        </div>

        {test && (
          <div
            ref={resultRef}
            className={`flex scroll-mb-20 items-start gap-2 rounded-md p-3 select-text ${test.ok ? "bg-emerald-50 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300" : "bg-red-50 text-red-800 dark:bg-red-950 dark:text-red-300"}`}
          >
            {test.ok ? <CheckCircle2 className="mt-0.5 size-4 shrink-0" /> : <XCircle className="mt-0.5 size-4 shrink-0" />}
            <span className="whitespace-pre-wrap">{test.ok ? `${test.r.serverVersion}${test.r.viaSsh ? ` — ${test.r.latencyMs} ms via SSH` : ""}` : test.msg}</span>
          </div>
        )}
      </div>

      <div className="sticky bottom-0 mt-4 border-t border-zinc-200 bg-zinc-50/90 backdrop-blur dark:border-zinc-800 dark:bg-zinc-950/90">
        <div className="mx-auto flex max-w-3xl items-center gap-2 px-6 py-3 xl:max-w-6xl">
          <button className="btn shrink-0 whitespace-nowrap" onClick={cancel} disabled={busy === "save"}>
            Annulla
          </button>
          <div className="mx-1 h-5 border-l border-zinc-300 dark:border-zinc-700" />
          {s.ssh && (
            <button className="btn shrink-0 whitespace-nowrap" onClick={runTest} disabled={!!busy}>
              {busy === "test" ? <Loader2 className="size-4 animate-spin" /> : <Plug className="size-4" />} Test SSH
            </button>
          )}
          <button className="btn btn-primary shrink-0 whitespace-nowrap" onClick={save} disabled={!!busy}>
            {busy === "save" ? <Loader2 className="size-4 animate-spin" /> : <Save className="size-4" />} {s.id ? "Salva" : "Salva e aggiungi risorsa"}
          </button>
          {test && (
            <span className={`flex min-w-0 items-center gap-1.5 truncate px-2 text-xs font-medium ${test.ok ? "text-emerald-700 dark:text-emerald-400" : "text-red-700 dark:text-red-400"}`}>
              {test.ok ? <CheckCircle2 className="size-4 shrink-0" /> : <XCircle className="size-4 shrink-0" />}
              <span className="truncate">{test.ok ? `SSH raggiungibile · ${test.r.latencyMs} ms` : `${test.save ? "Salvataggio" : "Connessione"} non riuscit${test.save ? "o" : "a"}`}</span>
            </span>
          )}
          <div className="flex-1" />
          {s.id && (
            <button className="btn btn-danger shrink-0 whitespace-nowrap" onClick={remove}>
              <Trash2 className="size-4" /> Elimina server
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

/** «Password sudo salvata»: remembered from the sudo dialog («Ricorda»), used after Touch ID. */
function SudoSaved({ serverId, user }: { serverId: string; user: string }) {
  const [saved, setSaved] = useState(false);
  useEffect(() => {
    sinlogApi.sudoSaved(serverId).then(setSaved, () => {});
  }, [serverId]);
  if (!saved) return null;
  return (
    <div className="col-span-6 flex items-center gap-2 text-xs text-zinc-600 dark:text-zinc-400">
      <Fingerprint className="size-4" />
      Password sudo di {user} salvata: le azioni con sudo chiedono solo Touch ID.
      <button
        type="button"
        className="underline hover:text-zinc-900 dark:hover:text-zinc-100"
        onClick={() => void sinlogApi.sudoForget(serverId).then(() => setSaved(false))}
        title="Toglie la password sudo dal portachiavi: la prossima azione con sudo la chiederà di nuovo"
      >
        Dimentica
      </button>
    </div>
  );
}
