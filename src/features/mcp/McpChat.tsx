/** The chat beside a dashboard (pageChat.ts): a «Servizi MCP» page's, or a personal dashboard's. */
import { Check, ListRestart, Loader2, Plus, Square } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { ChatItems } from "../ai/ChatPanel";
import { newPageChat, sendPage, stopPage, summarizePage, usePageChat } from "./pageChat";
import { questions } from "../ai/chatReset";

/** The chat of a «Servizi MCP» page: questions on that server, and boxes built for its dashboard. */
export function McpChat({ server, name }: { server: string; name: string }) {
  const ideas = ["Quali task ho assegnati, in ordine di priorità?", "Crea un box con le ore lavorate di oggi per progetto, come grafico a barre", "Crea un box con i miei task in corso, come elenco", "Mettimi in dashboard i numeri chiave della settimana"];
  return (
    <PageChat
      chat={server}
      ideas={ideas}
      intro={<p>Chiedi a Claude Code del Mac, con gli strumenti di «{name}»: risposte qui, oppure box da tenere in dashboard, che poi si aggiornano senza Claude.</p>}
      outro={<p>Può usare tutti gli strumenti di «{name}» senza chiedere conferma, anche quelli che scrivono.</p>}
      placeholder={`Chiedi su ${name}, o fatti costruire un box… (↩ invia, ⇧↩ a capo)`}
    />
  );
}

/** `wire`: what Claude gets for a message (the text shown, by default). */
export function PageChat({ chat: server, ideas, intro, outro, placeholder, wire }: { chat: string; ideas: string[]; intro: ReactNode; outro?: ReactNode; placeholder: string; wire?: (t: string) => string }) {
  const c = usePageChat(server);
  const [text, setText] = useState("");
  const bottom = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [c.items]);
  useEffect(() => input.current?.focus(), [server]);
  const send = (t = text) => {
    if (!t.trim() || c.busy) return;
    void sendPage(server, t, wire?.(t.trim()));
    setText("");
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col text-sm" onKeyDown={(e) => e.key === "Escape" && c.busy && stopPage(server)}>
      <div className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1 text-[11px] text-zinc-500 dark:border-zinc-800">
        {c.mcp.map((m) => (
          <span key={m.name} className={`rounded px-1.5 ${m.status === "connected" ? "bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300" : "bg-red-100 text-red-800 dark:bg-red-900/40 dark:text-red-300"}`}>
            {m.name}
            {m.status !== "connected" && ` · ${m.status}`}
          </span>
        ))}
        <span className="flex-1" />
        {questions(c.items) >= 2 && !c.busy && (
          <button className="flex shrink-0 items-center gap-0.5 rounded px-1 py-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Riassumi e ricomincia: Claude riassume questa conversazione e una chat nuova riparte da lì (utile quando è diventata lunga)" onClick={() => void summarizePage(server)}>
            <ListRestart className="size-3.5" /> Riassumi
          </button>
        )}
        <button className="flex shrink-0 items-center gap-0.5 rounded px-1 py-0.5 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Nuova chat: chiude questa, con qualche secondo per annullare" disabled={c.starting} onClick={() => void newPageChat(server)}>
          <Plus className="size-3.5" /> Nuova
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto px-3 py-2 select-text">
        {!c.items.length && (
          <div className="space-y-2 py-2 text-xs text-zinc-500">
            {intro}
            <ul className="list-disc space-y-0.5 pl-4">
              {ideas.map((q) => (
                <li key={q}>
                  <button className="text-left text-sky-600 hover:underline" onClick={() => send(q)}>
                    {q}
                  </button>
                </li>
              ))}
            </ul>
            {outro}
          </div>
        )}
        <ChatItems items={c.items} />
        {c.busy && c.items[c.items.length - 1]?.kind !== "assistant" && (
          <p className="flex items-center gap-2 py-1 text-xs text-zinc-500">
            <Loader2 className="size-3.5 animate-spin" /> {c.starting ? "Avvio Claude Code…" : "Claude sta lavorando…"}
          </p>
        )}
        <div ref={bottom} />
      </div>
      <footer className="space-y-1 border-t border-zinc-200 p-2 dark:border-zinc-800">
        <div className="flex items-center justify-end gap-2 text-[11px] text-zinc-500">
          {c.busy ? (
            <button className="btn px-2 py-0.5 text-xs" onClick={() => stopPage(server)} title="Ferma la risposta (Esc)">
              <Square className="size-3" /> Ferma
            </button>
          ) : (
            c.items.length > 0 && (
              <span className="flex items-center gap-1">
                <Check className="size-3" /> pronto
              </span>
            )
          )}
        </div>
        <textarea
          ref={input}
          className="field h-16 w-full resize-none text-xs"
          placeholder={placeholder}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              send();
            }
          }}
        />
      </footer>
    </div>
  );
}
