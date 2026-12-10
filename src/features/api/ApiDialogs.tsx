/** Environments (variables, secret ones in the keychain) and folder settings (headers, auth). */
import { KeyRound, Lock, LockOpen, Plus, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { errMsg } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { Modal } from "../../lib/Modal";
import { formDialog } from "../../lib/dialog";
import { apiApi, type EnvItem, type EnvOauth, type FolderData, type FolderItem, type OauthStatus, type Pair } from "./apiClient";
import { AuthEditor, PairsEditor } from "./RequestEditor";

export function EnvDialog({ serverId, envs, selected, onClose, onSaved }: { serverId: string; envs: EnvItem[]; selected: string | null; onClose: () => void; onSaved: (envs: EnvItem[], select: string | null) => void }) {
  const [list, setList] = useState<EnvItem[]>(() => envs.map((e) => ({ ...e, data: { ...e.data, vars: e.data.vars.map((v) => ({ ...v })) } })));
  const [cur, setCur] = useState<string | null>(selected && envs.some((e) => e.id === selected) ? selected : (envs[0]?.id ?? null));
  // Secret values typed here (env id → key → value), sent to the keychain on save.
  const [typed, setTyped] = useState<Record<string, Record<string, string>>>({});
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const listPane = usePaneSize("api:envlist", { def: 176, min: 120, max: 360 });
  const env = list.find((e) => e.id === cur) ?? null;
  const setEnv = (patch: Partial<EnvItem["data"]>) => setList((l) => l.map((e) => (e.id === cur ? { ...e, data: { ...e.data, ...patch } } : e)));
  const vars = env?.data.vars ?? [];
  const setVar = (i: number, patch: Partial<EnvItem["data"]["vars"][number]>) => setEnv({ vars: vars.map((v, j) => (j === i ? { ...v, ...patch } : v)) });
  const origSecrets = (id: string) => envs.find((e) => e.id === id)?.data.vars.filter((v) => v.secret).map((v) => v.key.trim()) ?? [];

  const add = () => {
    const e: EnvItem = { id: crypto.randomUUID(), serverId, kind: "env", data: { name: list.length ? `Ambiente ${list.length + 1}` : "Sviluppo", vars: [{ key: "base_url", value: "http://localhost", enabled: true }], sort: Date.now() } };
    setList([...list, e]);
    setCur(e.id);
  };

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      const removed = envs.filter((e) => !list.some((x) => x.id === e.id)).map((e) => e.id);
      if (removed.length) await apiApi.remove(removed);
      for (const e of list) {
        const keys = e.data.vars.filter((v) => v.secret).map((v) => v.key.trim());
        const values: Record<string, string | null> = {};
        // A secret renamed, removed or made visible: its old value leaves the keychain.
        for (const k of origSecrets(e.id)) if (!keys.includes(k)) values[k] = "";
        for (const [k, v] of Object.entries(typed[e.id] ?? {})) if (keys.includes(k.trim())) values[k.trim()] = v;
        if (Object.keys(values).length) await apiApi.envSecrets(e.id, values);
      }
      const clean = list.map((e) => ({ ...e, data: { ...e.data, vars: e.data.vars.filter((v) => v.key.trim()).map((v) => (v.secret ? { ...v, value: "" } : v)) } }));
      const saved = clean.length ? ((await apiApi.save(clean)) as EnvItem[]) : [];
      onSaved(saved, cur && saved.some((e) => e.id === cur) ? cur : null);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      title="Ambienti e variabili"
      wide
      help="api#ambienti-e-variabili"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-primary" onClick={() => void save()} disabled={busy}>
            Salva
          </button>
        </>
      }
    >
      <div className="flex min-h-80 gap-4">
        <div className="relative shrink-0 space-y-1 border-r border-zinc-200 pr-3 dark:border-zinc-800" style={{ width: listPane.size }}>
          {listPane.handle}
          {list.map((e) => (
            <button key={e.id} className={`block w-full truncate rounded px-2 py-1 text-left ${e.id === cur ? "bg-sky-100 dark:bg-sky-950" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => setCur(e.id)}>
              {e.data.name || "(senza nome)"}
            </button>
          ))}
          <button className="btn mt-2 w-full justify-center text-xs" onClick={add}>
            <Plus className="size-3.5" /> Nuovo ambiente
          </button>
        </div>
        <div className="min-w-0 flex-1">
          {env ? (
            <>
              <div className="mb-3 flex items-center gap-2">
                <input className="field flex-1" value={env.data.name} onChange={(e) => setEnv({ name: e.target.value })} placeholder="Nome (es. Produzione, Locale)" />
                <button
                  className="btn btn-danger"
                  title="Elimina questo ambiente"
                  onClick={() => {
                    setList(list.filter((e) => e.id !== env.id));
                    setCur(list.find((e) => e.id !== env.id)?.id ?? null);
                  }}
                >
                  <Trash2 className="size-4" />
                </button>
              </div>
              <div className="space-y-1">
                {[...vars, { key: "", value: "", enabled: true, secret: false }].map((v, i) => {
                  const last = i === vars.length;
                  const typedVal = typed[env.id]?.[v.key];
                  return (
                    <div key={i} className={`flex items-center gap-1.5 ${v.enabled ? "" : "opacity-50"}`}>
                      <input type="checkbox" className={last ? "invisible" : ""} checked={v.enabled} onChange={(e) => setVar(i, { enabled: e.target.checked })} />
                      <input
                        className="field w-0 flex-[2] py-1 font-mono text-xs"
                        placeholder="variabile"
                        value={v.key}
                        onChange={(e) => (last ? setEnv({ vars: [...vars, { key: e.target.value, value: "", enabled: true }] }) : setVar(i, { key: e.target.value }))}
                      />
                      {v.secret && (
                        <input
                          className="field w-0 flex-[2] py-1 font-mono text-xs"
                          placeholder="solo per: host"
                          title="Solo per: l'unico indirizzo (host) a cui le dashboard e la chat dell'Assistente possono mandare questo segreto. Vuoto: da lì non si usa."
                          value={v.host ?? ""}
                          onChange={(e) => setVar(i, { host: e.target.value.trim() })}
                        />
                      )}
                      {v.secret ? (
                        <input
                          type="password"
                          className="field w-0 flex-[3] py-1 font-mono text-xs"
                          placeholder={origSecrets(env.id).includes(v.key.trim()) ? "•••••• nel portachiavi (scrivi per cambiarlo)" : "valore segreto"}
                          value={typedVal ?? ""}
                          onChange={(e) => setTyped({ ...typed, [env.id]: { ...typed[env.id], [v.key]: e.target.value } })}
                        />
                      ) : (
                        <input
                          className="field w-0 flex-[3] py-1 font-mono text-xs"
                          placeholder="valore"
                          value={v.value}
                          onChange={(e) => (last ? setEnv({ vars: [...vars, { key: "", value: e.target.value, enabled: true }] }) : setVar(i, { value: e.target.value }))}
                        />
                      )}
                      <button
                        className={`rounded p-1 ${v.secret ? "text-amber-600" : "text-zinc-400 hover:text-zinc-700"} ${last ? "invisible" : ""}`}
                        title={v.secret ? "Segreta: il valore è nel portachiavi. Clic per renderla normale (il valore va riscritto)" : "Rendi segreta: il valore va nel portachiavi e non compare nella cronologia"}
                        onClick={() => {
                          if (v.secret) setVar(i, { secret: false, value: "" });
                          else {
                            if (v.value) setTyped({ ...typed, [env.id]: { ...typed[env.id], [v.key]: v.value } });
                            setVar(i, { secret: true, value: "" });
                          }
                        }}
                      >
                        {v.secret ? <Lock className="size-3.5" /> : <LockOpen className="size-3.5" />}
                      </button>
                      <button className={`rounded p-1 text-zinc-400 hover:text-red-600 ${last ? "invisible" : ""}`} title="Rimuovi" onClick={() => setEnv({ vars: vars.filter((_, j) => j !== i) })}>
                        <X className="size-3.5" />
                      </button>
                    </div>
                  );
                })}
              </div>
              {env.data.oauth && envs.some((e) => e.id === env.id) && <OauthRow envId={env.id} cfg={env.data.oauth} />}
              <p className="mt-3 text-xs text-zinc-500">
                Nelle richieste si usano come <code>{"{{base_url}}"}</code>. Un valore può usare altre variabili (<code>{"{{host}}/api"}</code>). Il lucchetto rende segreta una variabile: il valore resta nel portachiavi del sistema, non nel database di Skipper. «Solo per» lega un segreto a un indirizzo: le dashboard e la chat dell'Assistente lo mandano solo lì.
              </p>
            </>
          ) : (
            <p className="text-zinc-500">Nessun ambiente. Un ambiente raccoglie le variabili di un contesto (locale, collaudo, produzione): crea il primo.</p>
          )}
          {error && <p className="mt-3 text-sm text-red-600 select-text">{error}</p>}
        </div>
      </div>
    </Modal>
  );
}

/** OAuth of an environment (set by the Assistente's chat): its state, «Collega» and «Scollega». */
function OauthRow({ envId, cfg }: { envId: string; cfg: EnvOauth }) {
  const [st, setSt] = useState<OauthStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    void apiApi.oauthStatus(envId).then(setSt, () => {});
  }, [envId]);
  const connect = async () => {
    const v = await formDialog({
      title: "Collega con OAuth",
      body: `${cfg.grant === "client_credentials" ? "Chiede il token a" : "Apre nel browser la pagina di accesso di"} ${new URL(cfg.grant === "client_credentials" ? cfg.tokenUrl : cfg.authUrl).host}. Il token si manda solo all'host qui sotto.`,
      fields: [
        { name: "secret", label: "Client secret (vuoto: tiene quello salvato)", secret: true },
        { name: "host", label: "Il token si manda solo a", value: cfg.host || st?.host || "", placeholder: "api.esempio.it" },
      ],
      confirmLabel: "Collega",
    });
    if (!v) return;
    setBusy(true);
    setError(null);
    try {
      setSt(await apiApi.oauthConnect(envId, v.secret.trim() || null, v.host));
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="mt-3 rounded border border-zinc-200 p-2 text-xs dark:border-zinc-800">
      <div className="flex items-center gap-2">
        <KeyRound className="size-3.5 shrink-0 text-violet-600" />
        <span className="min-w-0 flex-1 truncate">
          <b>OAuth</b> · {new URL(cfg.tokenUrl).host} · {"{{oauth_token}}"} solo per <span className="font-mono">{cfg.host || "—"}</span> · {st?.connected ? <span className="text-emerald-600">collegato</span> : <span className="text-amber-600">non collegato</span>}
        </span>
        <button className="btn px-2 py-0.5 text-xs" disabled={busy} onClick={() => void connect()}>
          {busy ? "In attesa…" : st?.connected ? "Ricollega" : "Collega"}
        </button>
        {st?.connected && (
          <button className="btn px-2 py-0.5 text-xs" disabled={busy} onClick={() => void apiApi.oauthDisconnect(envId).then(setSt, (e) => setError(errMsg(e)))}>
            Scollega
          </button>
        )}
      </div>
      {error && <p className="mt-1 text-red-600 select-text">{error}</p>}
    </div>
  );
}

export function FolderDialog({ folder, parentAuth, onClose, onSave }: { folder: FolderItem; parentAuth: string; onClose: () => void; onSave: (d: FolderData) => void }) {
  const [d, setD] = useState<FolderData>({ ...folder.data, headers: folder.data.headers ?? [], auth: folder.data.auth ?? { type: "inherit" } });
  return (
    <Modal
      title={`Cartella «${folder.data.name}»`}
      wide
      help="api#cartelle"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-primary" onClick={() => onSave(d)}>
            Salva
          </button>
        </>
      }
    >
      <label className="mb-4 block">
        <span className="label">Nome</span>
        <input className="field" value={d.name} onChange={(e) => setD({ ...d, name: e.target.value })} />
      </label>
      <div className="mb-4">
        <span className="label">Header per tutte le richieste della cartella</span>
        <PairsEditor rows={d.headers ?? []} onChange={(headers: Pair[]) => setD({ ...d, headers })} placeholder={["header", "valore"]} />
      </div>
      <div>
        <span className="label">Autenticazione (usata dalle richieste con «Dalla cartella»)</span>
        <AuthEditor auth={d.auth ?? { type: "inherit" }} onChange={(auth) => setD({ ...d, auth })} inheritLabel={`Dalla cartella superiore (${parentAuth})`} />
      </div>
    </Modal>
  );
}
