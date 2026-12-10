import { CheckCircle2, KeyRound, Loader2, LogOut, RefreshCw, Users, XCircle } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, formatWhen, toAppError, withHostKeyPrompt, type SshAuth, type TeamSettings as Settings } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { Modal } from "../../lib/Modal";
import { announceSync, describeReport, refreshTeamStatus, syncTeam, useTeam } from "./team";

const DEFAULTS: Settings = {
  ssh: { host: "", port: 22, user: "", auth: { type: "agent" } },
  dir: "",
  displayName: "",
};

/** Where the team archive lives, who I am, and joining/creating it. */
export function TeamSettings({ onClose }: { onClose: () => void }) {
  const team = useTeam();
  const status = team.status;
  const [s, setS] = useState<Settings>(() => status?.settings ?? { ...DEFAULTS, displayName: status?.defaultDisplayName ?? "" });
  const [sshSecret, setSshSecret] = useState<string | undefined>(undefined);
  const [passphrase, setPassphrase] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => {
    refreshTeamStatus();
  }, []);
  // The status may arrive after the first render: start from the saved settings, not the defaults.
  const seeded = useRef(!!status);
  useEffect(() => {
    if (!status || seeded.current) return;
    seeded.current = true;
    setS(status.settings ?? { ...DEFAULTS, displayName: status.defaultDisplayName });
  }, [status]);

  const setSsh = (p: Partial<Settings["ssh"]>) => setS((x) => ({ ...x, ssh: { ...x.ssh, ...p } }));
  const joined = !!status?.joined;

  const run = async (label: string, action: () => Promise<string | void>) => {
    setBusy(label);
    setMsg(null);
    try {
      const text = await withHostKeyPrompt(action);
      await refreshTeamStatus();
      if (text) setMsg({ ok: true, text });
    } catch (e) {
      setMsg({ ok: false, text: toAppError(e).message });
    } finally {
      setBusy(null);
    }
  };

  const saveSettings = () => api.teamSaveSettings(s, sshSecret).then(() => setSshSecret(undefined));

  const join = () =>
    run("join", async () => {
      await saveSettings();
      const r = await api.teamJoin(passphrase);
      setPassphrase("");
      announceSync(r);
      const n = r.added.length + r.updated.length;
      return `Collegato al team: ${n} connession${n === 1 ? "e condivisa" : "i condivise"} ${n === 1 ? "disponibile" : "disponibili"}.`;
    });

  const create = () =>
    run("create", async () => {
      const ok = await confirmDialog({
        title: "Creare l'archivio del team?",
        body: `Verrà creato in ${s.ssh.user}@${s.ssh.host}:${s.dir}. Si fa una volta sola: i colleghi poi usano «Collega» con la stessa passphrase.\n\nLa passphrase non è recuperabile: conservala nel gestore password del team.`,
        confirmLabel: "Crea archivio",
      });
      if (!ok) return;
      await saveSettings();
      await api.teamInit(passphrase);
      setPassphrase("");
      return "Archivio creato. Ora puoi spuntare «Condivisa con il team» nelle connessioni e comunicare la passphrase ai colleghi.";
    });

  const save = () =>
    run("save", async () => {
      await saveSettings();
      return "Impostazioni salvate.";
    });

  const sync = () =>
    run("sync", async () => {
      await saveSettings();
      const r = await syncTeam(true);
      return (r && describeReport(r)) || "Già tutto aggiornato.";
    });

  const leave = () =>
    run("leave", async () => {
      const ok = await confirmDialog({
        title: "Scollegare questo computer dal team?",
        body: "La chiave del team viene rimossa dal Portachiavi. Le connessioni condivise restano su questo computer come connessioni private; l'archivio sul server non viene toccato.",
        confirmLabel: "Scollega",
        danger: true,
      });
      if (!ok) return;
      await api.teamLeave();
      return "Computer scollegato dal team.";
    });

  const auth = s.ssh.auth.type;
  return (
    <Modal
      title="Connessioni condivise con il team"
      onClose={onClose}
      help="team"
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Chiudi
          </button>
          <button className="btn" onClick={save} disabled={!!busy}>
            {busy === "save" && <Loader2 className="size-4 animate-spin" />} Salva impostazioni
          </button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <p className="text-xs text-zinc-500">
          Le connessioni condivise stanno cifrate in una cartella su un server che tutti raggiungono via SSH (NetBird). Non servono account: basta che la tua
          chiave SSH sia autorizzata sul server e che tu conosca la passphrase del team.
        </p>

        <div className={`flex items-center gap-2 rounded-md border p-2.5 text-sm ${joined ? "border-emerald-300 bg-emerald-50 dark:border-emerald-800 dark:bg-emerald-950/40" : "border-zinc-200 dark:border-zinc-800"}`}>
          <Users className="size-4 shrink-0 text-zinc-500" />
          <span className="flex-1">
            {joined ? (
              <>
                <b>Collegato al team</b>
                {team.lastSync && <span className="text-zinc-500"> · ultima sincronizzazione {formatWhen(team.lastSync.toISOString())}</span>}
                {team.error && <span className="block text-xs text-red-600">{team.error}</span>}
              </>
            ) : status?.settings ? (
              "Questo computer non è ancora collegato al team."
            ) : (
              "Condivisione con il team non configurata."
            )}
          </span>
          {joined && (
            <>
              <button className="btn" onClick={sync} disabled={!!busy}>
                {busy === "sync" ? <Loader2 className="size-4 animate-spin" /> : <RefreshCw className="size-4" />} Sincronizza
              </button>
              <button className="btn" onClick={leave} disabled={!!busy} title="Scollega questo computer">
                <LogOut className="size-4" />
              </button>
            </>
          )}
        </div>

        <div className="grid grid-cols-6 gap-3">
          <div className="col-span-3">
            <label className="label">Server dell'archivio</label>
            <input className="field" value={s.ssh.host} onChange={(e) => setSsh({ host: e.target.value })} placeholder="team-server" />
          </div>
          <div className="col-span-1">
            <label className="label">Porta</label>
            <input className="field" type="number" value={s.ssh.port} onChange={(e) => setSsh({ port: Number(e.target.value) })} />
          </div>
          <div className="col-span-2">
            <label className="label">Utente SSH</label>
            <input className="field" value={s.ssh.user} onChange={(e) => setSsh({ user: e.target.value })} placeholder="deploy" />
          </div>
          <div className="col-span-2">
            <label className="label">Autenticazione</label>
            <select
              className="field"
              value={auth}
              onChange={(e) => {
                const t = e.target.value;
                const a: SshAuth = t === "key" ? { type: "key", path: "~/.ssh/id_ed25519" } : t === "password" ? { type: "password" } : { type: "agent" };
                setSsh({ auth: a });
              }}
            >
              <option value="agent">ssh-agent</option>
              <option value="key">File chiave</option>
              <option value="password">Password</option>
            </select>
          </div>
          {s.ssh.auth.type === "key" && (
            <div className="col-span-2">
              <label className="label">Percorso chiave</label>
              <input className="field font-mono" value={s.ssh.auth.path} onChange={(e) => setSsh({ auth: { type: "key", path: e.target.value } })} />
            </div>
          )}
          {auth !== "agent" ? (
            <div className={s.ssh.auth.type === "key" ? "col-span-2" : "col-span-4"}>
              <label className="label">{auth === "key" ? "Passphrase chiave (opzionale)" : "Password SSH"}</label>
              <input
                className="field"
                type="password"
                value={sshSecret ?? ""}
                placeholder={status?.hasSshSecret ? "•••••• salvata" : ""}
                onChange={(e) => setSshSecret(e.target.value === "" ? undefined : e.target.value)}
              />
            </div>
          ) : (
            <p className="col-span-4 self-end pb-2 text-xs text-zinc-500">Usa le chiavi caricate nell'agent (ssh-add / Portachiavi di macOS).</p>
          )}
          <div className="col-span-3">
            <label className="label">Cartella sul server</label>
            <input className="field font-mono" value={s.dir} onChange={(e) => setS({ ...s, dir: e.target.value })} placeholder="~/skipper-shared" />
          </div>
          <div className="col-span-3">
            <label className="label">Il tuo nome (visibile ai colleghi)</label>
            <input className="field" value={s.displayName} onChange={(e) => setS({ ...s, displayName: e.target.value })} placeholder="Mario" />
          </div>
        </div>

        {!joined && (
          <div className="rounded-md border border-zinc-200 p-3 dark:border-zinc-800">
            <label className="label flex items-center gap-1.5">
              <KeyRound className="size-3.5" /> Passphrase del team
            </label>
            <input
              className="field"
              type="password"
              value={passphrase}
              onChange={(e) => setPassphrase(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && passphrase && join()}
              placeholder="la stessa per tutti i colleghi, almeno 12 caratteri"
            />
            <div className="mt-3 flex items-center gap-2">
              <button className="btn btn-primary" onClick={join} disabled={!!busy || !passphrase}>
                {busy === "join" ? <Loader2 className="size-4 animate-spin" /> : <Users className="size-4" />} Collega
              </button>
              <span className="text-xs text-zinc-500">all'archivio già creato da un collega</span>
              <div className="flex-1" />
              <button className="btn" onClick={create} disabled={!!busy || passphrase.length < 12} title="Solo la prima volta, per tutto il team">
                {busy === "create" && <Loader2 className="size-4 animate-spin" />} Crea archivio team
              </button>
            </div>
          </div>
        )}

        {msg && (
          <div
            className={`flex items-start gap-2 rounded-md p-3 select-text ${
              msg.ok ? "bg-emerald-50 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300" : "bg-red-50 text-red-800 dark:bg-red-950 dark:text-red-300"
            }`}
          >
            {msg.ok ? <CheckCircle2 className="mt-0.5 size-4 shrink-0" /> : <XCircle className="mt-0.5 size-4 shrink-0" />}
            <span className="whitespace-pre-wrap">{msg.text}</span>
          </div>
        )}
      </div>
    </Modal>
  );
}
