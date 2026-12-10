/**
 * «Da Gmail…» of Nuova indagine: the threads of the connected Google account (Gmail search
 * syntax), one click fills the investigation with subject, messages and screenshots.
 */
import { Loader2, Mail, Search, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { googleApi, toAppError, type GmailThread, type GmailThreadSummary, type GoogleStatus } from "../../lib/api";
import { openHelp } from "../../lib/help";

const QUERY_KEY = "connector:gmailQuery";
const DEFAULT_QUERY = "in:inbox newer_than:14d";

function savedQuery() {
  try {
    return localStorage.getItem(QUERY_KEY) || DEFAULT_QUERY;
  } catch {
    return DEFAULT_QUERY;
  }
}

const when = (iso: string) => {
  const d = new Date(iso);
  if (isNaN(d.getTime())) return "";
  return d.toDateString() === new Date().toDateString() ? d.toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" }) : d.toLocaleDateString("it", { day: "numeric", month: "short" });
};

export function GmailPicker({ onPick, onClose }: { onPick: (t: GmailThread, ownEmail: string | null) => void; onClose: () => void }) {
  const [st, setSt] = useState<GoogleStatus | null>(null);
  const [query, setQuery] = useState(savedQuery);
  const [list, setList] = useState<GmailThreadSummary[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const search = useCallback(async (q: string) => {
    setBusy("search");
    setError(null);
    try {
      setList(await googleApi.threads(q));
      try {
        localStorage.setItem(QUERY_KEY, q);
      } catch {
        /* not remembered */
      }
    } catch (e) {
      setError(toAppError(e).message);
      void googleApi.status().then(setSt, () => {});
    } finally {
      setBusy(null);
    }
  }, []);

  useEffect(() => {
    void googleApi.status().then((s) => {
      setSt(s);
      if (s.email) void search(savedQuery());
    }, (e) => setError(toAppError(e).message));
  }, [search]);

  const connect = async () => {
    setBusy("connect");
    setError(null);
    try {
      const s = await googleApi.connect();
      setSt(s);
      if (s.email) void search(query);
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(null);
    }
  };

  const pick = async (id: string) => {
    setBusy(id);
    setError(null);
    try {
      onPick(await googleApi.thread(id), st?.email ?? null);
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="anim-fade fixed inset-0 z-[60] flex items-center justify-center bg-black/50" onMouseDown={(e) => e.target === e.currentTarget && !busy && onClose()}>
      <div role="dialog" aria-label="Da Gmail" className="anim-pop flex h-[70vh] w-[640px] max-w-[calc(100vw-32px)] flex-col rounded-lg border border-zinc-200 bg-white shadow-xl dark:border-zinc-800 dark:bg-zinc-900">
        <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <Mail className="size-5 shrink-0 text-red-500" />
          <div className="min-w-0 flex-1">
            <div className="font-semibold">Da Gmail</div>
            <div className="truncate text-xs text-zinc-500">{st?.email ? `La mail del cliente: oggetto, messaggi e screenshot nell'indagine · ${st.email}` : "La mail del cliente: oggetto, messaggi e screenshot nell'indagine"}</div>
          </div>
          <button className="rounded p-1 hover:bg-zinc-100 dark:hover:bg-zinc-800" onClick={onClose} aria-label="Chiudi">
            <X className="size-4" />
          </button>
        </header>
        {st?.email && (
          <form
            className="flex items-center gap-2 border-b border-zinc-200 px-5 py-2 dark:border-zinc-800"
            onSubmit={(e) => {
              e.preventDefault();
              void search(query);
            }}
          >
            <Search className="size-4 shrink-0 text-zinc-400" />
            <input className="field flex-1 font-mono text-xs" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="from:cliente.it has:attachment newer_than:7d" autoFocus />
            <button className="btn" type="submit" disabled={!!busy}>
              {busy === "search" ? <Loader2 className="size-4 animate-spin" /> : null} Cerca
            </button>
          </form>
        )}
        <div className="min-h-0 flex-1 overflow-y-auto text-sm">
          {!st ? null : !st.email ? (
            <div className="flex flex-col items-center gap-3 px-8 py-12 text-center">
              <p className="text-zinc-600 dark:text-zinc-400">
                {st.configured ? "Collega il tuo account Google: Skipper chiede solo di leggere la posta, e il permesso resta su questo Mac." : "Manca il client Google di Skipper: si inserisce una volta in Impostazioni → Google."}
              </p>
              {st.configured && (
                <button className="btn btn-primary" onClick={() => void connect()} disabled={!!busy}>
                  {busy === "connect" ? <Loader2 className="size-4 animate-spin" /> : <Mail className="size-4" />} Collega account Google
                </button>
              )}
              {busy === "connect" && <p className="text-xs text-zinc-500">Consenti l'accesso nella pagina di Google che si è aperta nel browser, poi torna qui.</p>}
              <button className="text-xs text-sky-600 hover:underline" onClick={() => openHelp("agenti#da-gmail")}>
                Come funziona…
              </button>
            </div>
          ) : list === null ? (
            <p className="flex items-center gap-2 px-5 py-4 text-xs text-zinc-500">
              <Loader2 className="size-3.5 animate-spin" /> Ricerca in Gmail…
            </p>
          ) : list.length === 0 ? (
            <p className="px-5 py-4 text-xs text-zinc-500">Nessuna mail trovata. Prova per esempio «from:cliente.it» o «newer_than:30d».</p>
          ) : (
            <ul className="divide-y divide-zinc-100 dark:divide-zinc-800">
              {list.map((t) => (
                <li key={t.id}>
                  <button className="flex w-full items-start gap-3 px-5 py-2 text-left hover:bg-zinc-50 disabled:opacity-60 dark:hover:bg-zinc-800/40" onClick={() => void pick(t.id)} disabled={!!busy}>
                    <span className="min-w-0 flex-1">
                      <span className="flex items-center gap-2">
                        <span className="truncate font-medium">{t.from}</span>
                        {t.messages > 1 && <span className="shrink-0 text-xs text-zinc-500">{t.messages}</span>}
                        <span className="flex-1" />
                        {busy === t.id ? <Loader2 className="size-3.5 shrink-0 animate-spin" /> : <span className="shrink-0 text-xs text-zinc-500">{when(t.date)}</span>}
                      </span>
                      <span className="block truncate">{t.subject || "(senza oggetto)"}</span>
                      <span className="block truncate text-xs text-zinc-500">{t.snippet}</span>
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
        {error && <p className="mx-5 my-2 rounded bg-red-50 px-3 py-2 text-xs whitespace-pre-wrap text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      </div>
    </div>
  );
}
