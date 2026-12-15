/**
 * Batches of procedures prepared by Claude Code of the Mac («Usa Claude Code del Mac»): the
 * approval (one for the whole batch), the progress of the runs and the texts for the customer
 * («Messaggi da inviare»), kept in memory only — they contain the generated passwords.
 */
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Bot, Check, ClipboardCopy, Mail, MessageSquare, Square, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { errMsg } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { monitorApi } from "../../lib/monitor";
import { askReply } from "../terminal/ProposalDialog";
import { BATCH_EVENT, procApi, type Batch, type BatchEvent, type RenderedMessage, type RunEvent } from "./procApi";
import { RUN_LABEL, STATUS_ICON } from "./ProcedureRun";
import { askSudoPassword } from "../sinlog/services";

interface Active {
  batch: Batch;
  /** Per item: null = not started, "running", then the final status. */
  status: (string | null)[];
  why: (string | null)[];
  /** Step being run per item (title). */
  step: (string | null)[];
  done: string | null;
}

interface Msg {
  key: string;
  title: string;
  message: RenderedMessage;
}

export function BatchHost() {
  const [queue, setQueue] = useState<Batch[]>([]);
  const [active, setActive] = useState<Active | null>(null);
  const [messages, setMessages] = useState<Msg[]>([]);
  // Server of each approved batch, for the sudo password dialog.
  const servers = useRef(new Map<string, string>());
  const [error, setError] = useState<string | null>(null);
  const pane = usePaneSize("procBatch", { axis: "x", edge: "start", def: 420, min: 320, max: 900, reserve: 320 });

  useEffect(() => {
    void procApi.batches().then((b) => setQueue(b ?? []), () => {});
    // Texts not sent yet survive a reload of the window: the backend keeps them until «Fatto».
    void procApi.batchMessages().then((ms) => setMessages((cur) => [...cur, ...(ms ?? []).filter((m) => !cur.some((c) => c.key === m.key)).map((m) => ({ key: m.key, title: m.item || m.message.to, message: m.message }))]), () => {});
    const un = listen<BatchEvent>(BATCH_EVENT, ({ payload: ev }) => {
      if (ev.type === "pending") {
        setQueue((q) => (q.some((b) => b.id === ev.batch.id) ? q : [...q, ev.batch]));
        void monitorApi.notifyEventIfBackground("Claude Code chiede di eseguire delle procedure", `${ev.batch.serverName}: ${ev.batch.items.length} esecuzioni da approvare`);
      } else if (ev.type === "gone") {
        setQueue((q) => q.filter((b) => b.id !== ev.id));
      } else if (ev.type === "run") {
        onRun(ev.id, ev.index, ev.event);
      } else if (ev.type === "done") {
        setActive((a) => (a && a.batch.id === ev.id ? { ...a, done: ev.status } : a));
        void monitorApi.notifyEventIfBackground("Lotto di procedure terminato", RUN_LABEL[ev.status] ?? ev.status);
      }
    });
    return () => void un.then((f) => f());
  }, []);

  const onRun = (batchId: string, index: number, e: RunEvent) => {
    setActive((a) => {
      if (!a || a.batch.id !== batchId) return a;
      const next = { ...a, status: [...a.status], why: [...a.why], step: [...a.step] };
      if (e.event === "serverStart") next.status[index] = "running";
      if (e.event === "stepStart") next.step[index] = `passo ${e.step + 1}`;
      if (e.event === "serverEnd") {
        next.status[index] = e.status;
        next.why[index] = e.why;
        next.step[index] = null;
      }
      return next;
    });
    if (e.event === "serverEnd" && e.message) {
      const m = e.message;
      const key = `${batchId}:${index}`;
      setMessages((ms) => (ms.some((x) => x.key === key) ? ms : [...ms, { key, title: m.to || m.subject || `Esecuzione ${index + 1}`, message: m }]));
    }
    if (e.event === "waiting") void answerWait(batchId, e);
  };

  const answerWait = async (jobId: string, e: Extract<RunEvent, { event: "waiting" }>) => {
    if (e.kind === "confirm") {
      const ok = await confirmDialog({ title: "Conferma", body: e.text || "Continuare con i passi successivi?", confirmLabel: "Continua" });
      await procApi.answer(jobId, { ok });
    } else {
      const v = await askSudoPassword({ server: servers.current.get(jobId), message: e.text, wrong: e.wrong });
      await procApi.answer(jobId, v ? { ok: true, password: v.password, remember: v.remember } : { ok: false });
    }
  };

  const decide = async (b: Batch, approve: boolean) => {
    setError(null);
    let note = "";
    if (!approve) {
      const v = await formDialog({ title: "Rifiuta il lotto", body: "Una nota per Claude Code (facoltativa): cosa correggere.", fields: [{ name: "note", label: "Nota" }], confirmLabel: "Rifiuta" });
      if (!v) return;
      note = v.note ?? "";
    } else if (b.production) {
      const ok = await confirmProd({
        action: `Eseguire ${b.items.length === 1 ? "1 procedura" : `${b.items.length} procedure`}`,
        target: b.serverName,
        detail: "Skipper esegue le procedure in ordine, con il registro di produzione.",
        button: "Esegui in produzione",
      });
      if (!ok) return;
    }
    try {
      if (approve) servers.current.set(b.id, b.serverName);
      if (approve) setActive({ batch: b, status: b.items.map(() => null), why: b.items.map(() => null), step: b.items.map(() => null), done: null });
      await procApi.decide(b.id, approve, note);
      setQueue((q) => q.filter((x) => x.id !== b.id));
    } catch (e) {
      setError(errMsg(e));
    }
  };

  /** «Rispondi…»: a message for Claude Code, neither approving nor rejecting the batch. */
  const reply = async (b: Batch) => {
    setError(null);
    const message = await askReply("Claude Code");
    if (!message) return;
    try {
      await procApi.decide(b.id, false, "", message);
      setQueue((q) => q.filter((x) => x.id !== b.id));
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const mail = (m: RenderedMessage) => void openUrl(`mailto:${encodeURIComponent(m.to)}?subject=${encodeURIComponent(m.subject)}&body=${encodeURIComponent(m.body)}`).catch((e) => setError(errMsg(e)));

  const closePanel = async () => {
    if (messages.length) {
      const ok = await confirmDialog({ title: "Testi per il cliente non salvati", body: `Restano ${messages.length} testi con le password: Skipper non li salva, chiudendo li perdi. Li hai già inviati?`, confirmLabel: "Sì, chiudi", danger: true });
      if (!ok) return;
    }
    for (const m of messages) void procApi.batchMessageDone(m.key);
    setMessages([]);
    setActive(null);
  };

  const b = queue[0];
  const running = active && !active.done;
  return (
    <>
      {b && (
        <div className="anim-fade fixed inset-0 z-50 flex items-center justify-center bg-black/50">
          <div role="dialog" aria-label="Lotto di procedure" className={`anim-pop flex max-h-[calc(100vh-64px)] w-[860px] max-w-[calc(100vw-32px)] flex-col rounded-lg border bg-white shadow-xl dark:bg-zinc-900 ${b.production ? "border-red-500" : "border-zinc-200 dark:border-zinc-800"}`}>
            <header className="flex items-center gap-2 border-b border-zinc-200 px-5 py-3 dark:border-zinc-800">
              <Bot className="size-5 shrink-0 text-violet-600" />
              <div className="min-w-0 flex-1 font-semibold">
                Claude Code chiede di eseguire {b.items.length === 1 ? "una procedura" : `${b.items.length} procedure`} su «{b.serverName}»
              </div>
              {b.production && <span className="rounded bg-red-600 px-1.5 text-[11px] font-bold text-white">PRODUZIONE</span>}
              {queue.length > 1 && <span className="text-xs text-zinc-500">+{queue.length - 1} in coda</span>}
            </header>
            <div className="min-h-0 flex-1 space-y-3 overflow-auto px-5 py-4 text-sm">
              {b.note && <blockquote className="border-l-4 border-violet-400 bg-violet-50 px-3 py-2 whitespace-pre-wrap select-text dark:bg-violet-950/30">{b.note}</blockquote>}
              <p className="text-zinc-600 dark:text-zinc-300">Ogni esecuzione ha già superato il controllo a vuoto sul server. Approvando, Skipper le esegue in ordine; le password le genera Skipper e i testi per il cliente restano qui.</p>
              <table className="w-full border-collapse text-xs">
                <thead>
                  <tr className="border-b border-zinc-200 text-left text-zinc-500 dark:border-zinc-800">
                    <th className="py-1 pr-2">#</th>
                    <th className="py-1 pr-2">Procedura</th>
                    <th className="py-1 pr-2">Dati</th>
                    <th className="py-1">Controllo</th>
                  </tr>
                </thead>
                <tbody>
                  {b.items.map((it, i) => (
                    <tr key={i} className="border-b border-zinc-100 align-top dark:border-zinc-800">
                      <td className="py-1 pr-2 text-zinc-500 tabular-nums">{i + 1}</td>
                      <td className="py-1 pr-2 whitespace-nowrap" title={it.steps.map((t, k) => `${k + 1}. ${t}`).join("\n")}>
                        {it.title}
                        {it.source === "draft" ? (
                          <span className="ml-1 rounded bg-amber-100 px-1 text-[10px] text-amber-900 dark:bg-amber-900 dark:text-amber-100">bozza</span>
                        ) : it.dirty ? (
                          <span className="ml-1 rounded bg-amber-100 px-1 text-[10px] text-amber-900 dark:bg-amber-900 dark:text-amber-100">non pubblicata</span>
                        ) : null}
                        <span className="block text-zinc-500">{it.key}</span>
                      </td>
                      <td className="py-1 pr-2 select-text">
                        {it.values
                          .filter(([, v]) => v)
                          .map(([k, v]) => (
                            <span key={k} className="mr-2 inline-block">
                              <span className="text-zinc-500">{k}:</span> {v}
                            </span>
                          ))}
                      </td>
                      <td className="py-1">{it.check.every((c) => c.ok) ? STATUS_ICON.ok : STATUS_ICON.failed}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              {error && <p className="text-xs text-red-600">{error}</p>}
            </div>
            <footer className="flex justify-end gap-2 border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
              <button className="btn" onClick={() => void decide(b, false)}>
                <X className="size-4" /> Rifiuta…
              </button>
              <button className="btn" onClick={() => void reply(b)} title="Una domanda o una precisazione, senza approvare né rifiutare: Claude Code risponde e, se serve, ripropone il lotto">
                <MessageSquare className="size-4" /> Rispondi…
              </button>
              <button className={`btn ${b.production ? "btn-danger" : "btn-primary"}`} disabled={!!running} title={running ? "Aspetta la fine del lotto in corso" : undefined} onClick={() => void decide(b, true)}>
                <Check className="size-4" /> Approva ed esegui
              </button>
            </footer>
          </div>
        </div>
      )}
      {(active || messages.length > 0) && (
        <aside className="fixed top-12 right-0 bottom-8 z-40 flex flex-col border-l border-zinc-200 bg-white shadow-xl dark:border-zinc-800 dark:bg-zinc-900" style={{ width: pane.size }}>
          {pane.handle}
          <div className="flex items-center gap-2 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800">
            <Bot className="size-4 text-violet-600" />
            <span className="flex-1 truncate font-semibold">Procedure di Claude Code</span>
            {running ? (
              <button className="btn btn-danger px-2 py-0.5 text-xs" onClick={() => void procApi.cancel(active.batch.id)}>
                <Square className="size-3" /> Ferma
              </button>
            ) : (
              <button className="btn px-1.5 py-1" onClick={() => void closePanel()} title="Chiudi">
                <X className="size-3.5" />
              </button>
            )}
          </div>
          <div className="min-h-0 flex-1 space-y-3 overflow-auto p-3 text-sm">
            {active && (
              <section>
                <h3 className="mb-1 text-xs font-semibold text-zinc-500 uppercase">
                  {active.batch.serverName} · {active.done ? (RUN_LABEL[active.done] ?? active.done) : "in corso"}
                </h3>
                <ul className="space-y-1">
                  {active.batch.items.map((it, i) => {
                    const st = active.status[i];
                    const icon = st === "running" ? STATUS_ICON.running : st === "ok" ? STATUS_ICON.ok : st === "failed" ? STATUS_ICON.failed : st === "cancelled" ? STATUS_ICON.skipped : STATUS_ICON.pending;
                    const key = it.key;
                    return (
                      <li key={i}>
                        <div className="flex items-center gap-2">
                          {icon}
                          <span className="flex-1 truncate">
                            {it.title} <span className="text-zinc-500">{key}</span>
                          </span>
                          {active.step[i] && <span className="text-xs text-zinc-500">{active.step[i]}</span>}
                        </div>
                        {active.why[i] && <p className="ml-5.5 text-xs whitespace-pre-wrap text-red-600 select-text">{active.why[i]}</p>}
                      </li>
                    );
                  })}
                </ul>
              </section>
            )}
            {messages.length > 0 && (
              <section className="space-y-2">
                <h3 className="text-xs font-semibold text-zinc-500 uppercase">Messaggi da inviare ({messages.length})</h3>
                <p className="text-xs text-zinc-500">Contengono le password: Skipper non li salva. Toglili con «Fatto» dopo averli inviati.</p>
                {messages.map((m) => (
                  <div key={m.key} className="rounded-lg border border-emerald-300 bg-emerald-50 p-2 dark:border-emerald-800 dark:bg-emerald-950/40">
                    <p className="text-xs text-zinc-600 dark:text-zinc-400">A: {m.message.to}</p>
                    {m.message.subject && <p className="text-xs text-zinc-600 dark:text-zinc-400">Oggetto: {m.message.subject}</p>}
                    <pre className="mt-1 max-h-48 overflow-auto rounded bg-white p-2 text-xs whitespace-pre-wrap select-text dark:bg-zinc-900">{m.message.body}</pre>
                    <div className="mt-1 flex flex-wrap gap-1.5">
                      <button className="btn text-xs" onClick={() => void navigator.clipboard.writeText(m.message.body)}>
                        <ClipboardCopy className="size-3.5" /> Copia
                      </button>
                      <button className="btn text-xs" onClick={() => mail(m.message)}>
                        <Mail className="size-3.5" /> Apri in Mail
                      </button>
                      <button
                        className="btn text-xs"
                        onClick={() => {
                          void procApi.batchMessageDone(m.key);
                          setMessages((ms) => ms.filter((x) => x.key !== m.key));
                        }}
                      >
                        <Check className="size-3.5" /> Fatto
                      </button>
                    </div>
                  </div>
                ))}
              </section>
            )}
            {error && <p className="text-xs text-red-600">{error}</p>}
          </div>
        </aside>
      )}
    </>
  );
}
