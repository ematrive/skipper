/**
 * «Password»: the logins kept in Skipper. List on the left (search), the chosen login on the
 * right, editable. Password and notes stay hidden until «Mostra» (Touch ID); they are sent to
 * the backend only when changed. The Pagine web use the same logins (🔑 in their bar).
 */
import { useEffect, useMemo, useRef, useState } from "react";
import { Copy, Dices, Eye, EyeOff, FileUp, Globe, KeyRound, Lock, LockOpen, Plus, Search, Trash2 } from "lucide-react";
import { usePaneSize } from "../../lib/colwidths";
import { confirmDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";
import { errMsg } from "../../lib/api";
import { fuzzy } from "../../lib/fuzzy";
import { HelpButton } from "../help/HelpButton";
import {
  copyPassword,
  copyUsername,
  generatePassword,
  importCsv,
  lockPasswords,
  loginHost,
  pwApi,
  PW_EVENT,
  reloadLogins,
  revealLogin,
  takePwRequest,
  unlockPasswords,
  usePasswords,
  type Login,
  type PwRequest,
} from "../../lib/passwords";

interface Draft {
  id: string | null;
  name: string;
  url: string;
  username: string;
  password: string;
  note: string;
  /** Password / notes typed: sent on save (untouched: kept as they are). */
  pwSet: boolean;
  noteSet: boolean;
  /** Password and notes shown with Touch ID (not changed): hidden again when the passwords lock. */
  revealed: boolean;
}

const fromLogin = (l: Login | null, prefill?: { url?: string; username?: string }): Draft => ({
  id: l?.id ?? null,
  name: l?.name ?? "",
  url: l?.url ?? prefill?.url ?? "",
  username: l?.username ?? prefill?.username ?? "",
  password: "",
  note: "",
  pwSet: false,
  noteSet: false,
  revealed: false,
});

export function PasswordsView() {
  const { logins, lock } = usePasswords();
  const pane = usePaneSize("passwordsList", { def: 300, min: 200, max: 560 });
  const [q, setQ] = useState("");
  const [sel, setSel] = useState<string | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [showPw, setShowPw] = useState(false);
  const [busy, setBusy] = useState(false);

  const pick = (l: Login | null, prefill?: { url?: string; username?: string }) => {
    setSel(l?.id ?? null);
    setDraft(fromLogin(l, prefill));
    setShowPw(false);
  };

  // Opened from a page (🔑) or ⌘K: on a login, or on a new one for that site. Kept until the
  // logins are loaded (a login asked for at start).
  const wanted = useRef<PwRequest | null | undefined>(undefined);
  if (wanted.current === undefined) wanted.current = takePwRequest();
  const [asked, setAsked] = useState(0);
  useEffect(() => {
    const on = () => {
      wanted.current = takePwRequest();
      setAsked((n) => n + 1);
    };
    window.addEventListener(PW_EVENT, on);
    return () => window.removeEventListener(PW_EVENT, on);
  }, []);
  useEffect(() => {
    const r = wanted.current;
    if (r?.create) {
      wanted.current = null;
      return pick(null, r.create);
    }
    if (r?.select) {
      const l = logins.find((x) => x.id === r.select);
      if (!l && !logins.length) return;
      wanted.current = null;
      if (l) return pick(l);
    }
    wanted.current = null;
    // Nothing chosen yet, or the login was deleted: the first one.
    if (!draft && logins.length) pick(logins[0]);
    else if (draft?.id && !logins.some((l) => l.id === draft.id)) pick(logins[0] ?? null);
  }, [logins, draft, asked]);

  const shown = useMemo(() => {
    const n = q.trim();
    if (!n) return logins;
    return logins
      .map((l) => ({ l, s: fuzzy(`${l.name} ${l.username} ${loginHost(l)}`, n) }))
      .filter((x) => x.s !== null)
      .sort((a, b) => b.s! - a.s!)
      .map((x) => x.l);
  }, [logins, q]);

  const current = draft?.id ? (logins.find((l) => l.id === draft.id) ?? null) : null;
  const dirty = !!draft && (draft.pwSet || draft.noteSet || draft.name !== (current?.name ?? "") || draft.url !== (current?.url ?? fromLogin(null).url) || draft.username !== (current?.username ?? ""));

  const reveal = async () => {
    if (!current) return;
    const r = await revealLogin(current);
    if (!r || !draft) return;
    setDraft({ ...draft, password: r.password, note: r.note, revealed: true });
    setShowPw(true);
  };

  // Locked again (time out, screen locked, «Blocca»): what was only shown is hidden again.
  useEffect(() => {
    if (lock.unlocked) return;
    setDraft((d) => (d?.revealed ? { ...d, password: d.pwSet ? d.password : "", note: d.noteSet ? d.note : "", revealed: false } : d));
    setShowPw(false);
  }, [lock.unlocked]);

  const save = async () => {
    if (!draft) return;
    setBusy(true);
    try {
      const l = await pwApi.save({
        id: draft.id,
        name: draft.name,
        url: draft.url,
        username: draft.username,
        password: draft.pwSet ? draft.password : null,
        note: draft.noteSet ? draft.note : null,
      });
      await reloadLogins();
      pick(l);
      notify(`Password salvata: ${l.name}`, "info", { key: "pw-saved" });
    } catch (e) {
      notify(errMsg(e), "err");
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!current) return;
    const ok = await confirmDialog({ title: `Eliminare ${current.name}?`, body: "La password e le note vengono cancellate da Skipper. Il sito non viene toccato.", confirmLabel: "Elimina", danger: true });
    if (!ok) return;
    try {
      await pwApi.remove(current.id);
      setDraft(null);
      await reloadLogins();
    } catch (e) {
      notify(errMsg(e), "err");
    }
  };

  const mins = Math.ceil(lock.secondsLeft / 60);
  return (
    <div className="flex h-full flex-col">
      <header className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <h1 className="flex items-center gap-2 font-semibold">
          <KeyRound className="size-4 text-sky-600" /> Password
        </h1>
        <span className="text-xs text-zinc-500">{logins.length === 1 ? "1 voce" : `${logins.length} voci`}</span>
        <div className="flex-1" />
        {lock.unlocked ? (
          <button className="btn" title={`Sbloccate con Touch ID: si richiudono tra ${mins} min o quando blocchi lo schermo`} onClick={() => void lockPasswords()}>
            <LockOpen className="size-4 text-amber-600" /> Blocca
          </button>
        ) : (
          <button className="btn" title="Touch ID (o la password del Mac): poi mostri, copi e compili senza chiederlo di nuovo per qualche minuto" onClick={() => void unlockPasswords()}>
            <Lock className="size-4" /> Sblocca
          </button>
        )}
        <button className="btn" title="Importa le password esportate da Chrome (chrome://password-manager › Impostazioni › Esporta), Safari o Firefox" onClick={() => void importCsv()}>
          <FileUp className="size-4" /> Importa CSV
        </button>
        <button className="btn btn-primary" onClick={() => pick(null)}>
          <Plus className="size-4" /> Nuova
        </button>
        <HelpButton topic="password" />
      </header>
      <div className="flex min-h-0 flex-1">
        <div className="relative flex shrink-0 flex-col border-r border-zinc-200 dark:border-zinc-800" style={{ width: pane.size }}>
          {pane.handle}
          <div className="relative p-2">
            <Search className="absolute top-4 left-4 size-3.5 text-zinc-400" />
            <input className="field pl-7" placeholder="Cerca nome, utente, sito…" value={q} onChange={(e) => setQ(e.target.value)} />
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
            {shown.map((l) => (
              <button
                key={l.id}
                className={`flex w-full flex-col rounded-md px-2 py-1.5 text-left ${sel === l.id ? "bg-sky-600 text-white" : "hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
                onClick={() => pick(l)}
                onDoubleClick={() => void copyPassword(l)}
                title="Doppio clic: copia la password"
              >
                <span className="flex items-center gap-1.5 truncate font-medium">
                  {l.origin ? <Globe className="size-3.5 shrink-0 opacity-60" /> : <KeyRound className="size-3.5 shrink-0 opacity-60" />}
                  <span className="truncate">{l.name}</span>
                </span>
                <span className={`truncate text-xs ${sel === l.id ? "text-sky-100" : "text-zinc-500"}`}>{[l.username, loginHost(l)].filter(Boolean).join(" · ") || "—"}</span>
              </button>
            ))}
            {!logins.length && (
              <p className="p-3 text-sm text-zinc-500">
                Nessuna password. Aggiungine una con <b>Nuova</b>, importa quelle di Chrome con <b>Importa CSV</b>, oppure accedi a un sito in una pagina web: Skipper chiede se salvarla.
              </p>
            )}
            {!!logins.length && !shown.length && <p className="p-3 text-sm text-zinc-500">Nessuna voce trovata.</p>}
          </div>
        </div>
        <div className="min-w-0 flex-1 overflow-y-auto p-6">
          {draft && (
            <form
              className="flex max-w-xl flex-col gap-4"
              onSubmit={(e) => {
                e.preventDefault();
                void save();
              }}
            >
              <h2 className="text-lg font-semibold">{draft.id ? current?.name : "Nuova password"}</h2>
              <label className="flex flex-col gap-1 text-sm">
                <span className="text-zinc-500">Nome</span>
                <input className="field" value={draft.name} placeholder={loginHost({ origin: draft.url }) || "Portale del cliente, VPN ufficio…"} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
              </label>
              <label className="flex flex-col gap-1 text-sm">
                <span className="text-zinc-500">Sito (facoltativo: con l'indirizzo la password si usa nelle pagine web)</span>
                <div className="flex gap-2">
                  <input className="field flex-1" value={draft.url} placeholder="https://portale.cliente.it/" onChange={(e) => setDraft({ ...draft, url: e.target.value })} />
                  {current?.origin && (
                    <button type="button" className="btn" title="Apri nel browser" onClick={() => void import("@tauri-apps/plugin-opener").then((o) => o.openUrl(current.url || current.origin)).catch((e) => notify(errMsg(e), "err"))}>
                      <Globe className="size-4" />
                    </button>
                  )}
                </div>
              </label>
              <label className="flex flex-col gap-1 text-sm">
                <span className="text-zinc-500">Utente</span>
                <div className="flex gap-2">
                  <input className="field flex-1" value={draft.username} autoComplete="off" onChange={(e) => setDraft({ ...draft, username: e.target.value })} />
                  {current && (
                    <button type="button" className="btn" title="Copia l'utente" onClick={() => void copyUsername(current)}>
                      <Copy className="size-4" />
                    </button>
                  )}
                </div>
              </label>
              <label className="flex flex-col gap-1 text-sm">
                <span className="text-zinc-500">Password</span>
                <div className="flex gap-2">
                  <input
                    className="field flex-1 font-mono"
                    type={showPw ? "text" : "password"}
                    autoComplete="new-password"
                    value={draft.password}
                    placeholder={current && !draft.pwSet && !draft.revealed ? "•••••••• salvata: Mostra per vederla, o scrivine una nuova" : ""}
                    onChange={(e) => setDraft({ ...draft, password: e.target.value, pwSet: true })}
                  />
                  {current && !draft.pwSet && !draft.revealed ? (
                    <button type="button" className="btn" title="Mostra la password e le note (Touch ID)" onClick={() => void reveal()}>
                      <Eye className="size-4" /> Mostra
                    </button>
                  ) : (
                    <button type="button" className="btn" title={showPw ? "Nascondi" : "Mostra"} onClick={() => setShowPw(!showPw)}>
                      {showPw ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
                    </button>
                  )}
                  {current && (
                    <button type="button" className="btn" title="Copia la password (Touch ID); gli appunti si svuotano dopo 30 secondi" onClick={() => void copyPassword(current)}>
                      <Copy className="size-4" />
                    </button>
                  )}
                  <button
                    type="button"
                    className="btn"
                    title="Genera una password nuova (20 caratteri)"
                    onClick={() => {
                      setDraft({ ...draft, password: generatePassword(20, true), pwSet: true });
                      setShowPw(true);
                    }}
                  >
                    <Dices className="size-4" />
                  </button>
                </div>
              </label>
              <label className="flex flex-col gap-1 text-sm">
                <span className="text-zinc-500">Note (cifrate come la password)</span>
                <textarea
                  className="field min-h-24 font-mono"
                  value={draft.note}
                  readOnly={!!current?.hasNote && !draft.noteSet && !draft.revealed}
                  placeholder={current?.hasNote && !draft.noteSet && !draft.revealed ? "Note nascoste: Mostra per vederle e modificarle" : "PIN, domande di sicurezza, codici di recupero…"}
                  onChange={(e) => setDraft({ ...draft, note: e.target.value, noteSet: true })}
                />
              </label>
              <div className="flex items-center gap-2">
                <button type="submit" className="btn btn-primary" disabled={busy || !dirty || (!draft.name.trim() && !draft.url.trim())}>
                  Salva
                </button>
                {dirty && current && (
                  <button type="button" className="btn" onClick={() => pick(current)}>
                    Annulla
                  </button>
                )}
                <div className="flex-1" />
                {current && (
                  <button type="button" className="btn btn-danger" onClick={() => void remove()}>
                    <Trash2 className="size-4" /> Elimina
                  </button>
                )}
              </div>
              {current?.lastUsedAt ? <p className="text-xs text-zinc-500">Usata l'ultima volta il {new Date(current.lastUsedAt).toLocaleString("it-IT")}</p> : null}
            </form>
          )}
        </div>
      </div>
    </div>
  );
}
