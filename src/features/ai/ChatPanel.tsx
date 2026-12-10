/**
 * The Assistente's chat on the right (⌘J): questions about the servers, the data and Skipper
 * itself, answered by the Claude Code of this Mac with Skipper's tools. Messages, the tools
 * it used, the servers opened for this chat and the screen sent along are all visible.
 */
import { openUrl } from "@tauri-apps/plugin-opener";
import { AlertTriangle, Check, Copy, Loader2, Paperclip, Plus, Sparkles, Square, ListRestart, Wrench, X } from "lucide-react";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { api, type ServerConfig } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { notify } from "../../lib/notify";
import { Markdown } from "../help/Markdown";
import { clipboardWrite } from "../terminal/TerminalPane";
import { closeChat, newChat, revokeAccess, sendChat, setUseScreen, stopChat, summarizeAndRestart, takeDraft, useChat, type ChatItem } from "./chatStore";
import { questions } from "./chatReset";
import { currentAiContext } from "../../lib/aiContext";

/** Names of the servers (for the chips of the access granted). */
let servers: ServerConfig[] = [];
const serverName = (id: string) => servers.find((s) => s.id === id)?.name ?? id;

const TOOL_NAMES: Record<string, string> = {
  servers: "Elenco dei server",
  request_access: "Chiede l'accesso",
  manual_search: "Cerca nella guida",
  manual_read: "Legge la guida",
  open_view: "Apre una vista",
  open_query: "Scrive una query",
  type_command: "Scrive un comando",
  start_investigation: "Prepara un'indagine",
  shell_exec: "Comando sul server",
  notes_search: "Cerca nelle note",
  note_read: "Legge una nota",
  note_write: "Scrive una nota",
};

const MCP_STATUS: Record<string, string> = { connected: "connesso", failed: "non connesso (URL o token? Impostazioni → Server MCP)", "needs-auth": "serve l'accesso (token mancante o scaduto)", pending: "in connessione" };

function ToolLine({ it }: { it: Extract<ChatItem, { kind: "tool" }> }) {
  return (
    <div className="flex items-center gap-1.5 py-0.5 text-[11px] text-zinc-500" title={`${it.name} ${it.summary}`}>
      {it.state === "run" ? <Loader2 className="size-3 shrink-0 animate-spin" /> : it.state === "err" ? <AlertTriangle className="size-3 shrink-0 text-amber-500" /> : <Wrench className="size-3 shrink-0" />}
      <span className="shrink-0 font-medium">{TOOL_NAMES[it.name] ?? it.name.replace(/_/g, " ")}</span>
      <span className="min-w-0 truncate">{it.summary}</span>
    </div>
  );
}

const code = (body: string, lang: string, key: string) => (
  <div key={key} className="group/code relative my-2">
    <pre className="overflow-auto rounded-md bg-zinc-100 p-2.5 pr-10 font-mono text-xs select-text dark:bg-zinc-950">{body}</pre>
    <button className="absolute top-1 right-1 rounded bg-white/80 p-1 opacity-60 group-hover/code:opacity-100 hover:bg-white dark:bg-zinc-800/80" title={`Copia${lang ? ` (${lang})` : ""}`} onClick={() => void clipboardWrite(body).then(() => notify("Copiato"))}>
      <Copy className="size-3.5" />
    </button>
  </div>
);
const md = { image: () => undefined, link: (href: string) => void (/^https?:/.test(href) && openUrl(href)), code };

/** The messages of a chat (also the one of a «Servizi MCP» page). */
export function ChatItems({ items }: { items: ChatItem[] }) {
  return (
    <>
      {items.map((it, i) =>
        it.kind === "user" ? (
          <div key={i} className="my-2 ml-8 rounded-lg bg-violet-50 px-2.5 py-1.5 whitespace-pre-wrap dark:bg-violet-950/40">
            {it.text}
            {it.screen && (
              <div className="mt-0.5 flex items-center gap-1 text-[10px] text-zinc-500">
                <Paperclip className="size-3" /> {it.screen}
              </div>
            )}
          </div>
        ) : it.kind === "assistant" ? (
          <div key={i} className="my-1">
            <Markdown source={it.text} ctx={md} />
          </div>
        ) : it.kind === "tool" ? (
          <ToolLine key={i} it={it} />
        ) : (
          <p key={i} className={`my-1 text-xs ${it.tone === "err" ? "text-red-600" : "text-zinc-500"}`}>
            {it.text}
          </p>
        ),
      )}
    </>
  );
}

export function ChatPanel() {
  const c = useChat();
  const { size, handle } = usePaneSize("ai:chat", { axis: "x", edge: "start", def: 460, min: 340, max: 1000, reserve: 320 });
  const [text, setText] = useState("");
  const [, force] = useState(0);
  const bottom = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    void api.listServers().then((s) => ((servers = s), force((n) => n + 1)), () => {});
  }, [c.granted.length]);
  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [c.items]);
  useEffect(() => {
    if (c.open) input.current?.focus();
  }, [c.open]);
  // A question to finish (e.g. «Chiedi all'Assistente» on a news): in the field, cursor at the end.
  useEffect(() => {
    if (!c.draft || !c.open) return;
    setText(c.draft);
    takeDraft();
    requestAnimationFrame(() => {
      const el = input.current;
      if (!el) return;
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
    });
  }, [c.draft, c.open]);
  // The screen that would be sent, refreshed when the panel gets the pointer.
  const screen = useSyncExternalStore(
    () => () => {},
    () => (c.useScreen ? (currentAiContext()?.label ?? null) : null),
  );
  if (!c.open) return null;

  const send = () => {
    if (!text.trim() || c.busy) return;
    void sendChat(text);
    setText("");
  };

  return (
    <aside
      className="anim-fade fixed top-0 right-0 bottom-0 z-40 flex flex-col border-l border-zinc-200 bg-white text-sm shadow-2xl dark:border-zinc-800 dark:bg-zinc-900"
      style={{ width: size }}
      onKeyDown={(e) => e.key === "Escape" && (c.busy ? stopChat() : closeChat())}
    >
      {handle}
      <header className="flex items-center gap-2 border-b border-zinc-200 px-3 py-2 dark:border-zinc-800">
        <Sparkles className="size-4 shrink-0 text-violet-500" />
        <span className="min-w-0 flex-1 truncate font-semibold">Assistente</span>
        {questions(c.items) >= 2 && !c.busy && (
          <button className="flex items-center gap-1 rounded px-1.5 py-1 text-xs hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Claude riassume questa conversazione e una chat nuova riparte da lì: utile quando è diventata lunga" onClick={() => void summarizeAndRestart()}>
            <ListRestart className="size-3.5" /> Riassumi e ricomincia
          </button>
        )}
        <button className="flex items-center gap-1 rounded px-1.5 py-1 text-xs hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Nuova chat: chiude questa (e gli accessi concessi), con qualche secondo per annullare" disabled={c.starting} onClick={() => void newChat(c.granted.map(serverName))}>
          <Plus className="size-3.5" /> Nuova chat
        </button>
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-700" title="Chiudi (⌘J o Esc): la chat resta" onClick={closeChat}>
          <X className="size-4" />
        </button>
      </header>
      {c.granted.length > 0 && (
        <div className="flex flex-wrap items-center gap-1 border-b border-zinc-200 px-3 py-1 text-[11px] dark:border-zinc-800">
          <span className="text-zinc-500">Aperti per questa chat:</span>
          {c.granted.map((id) => (
            <span key={id} className="flex items-center gap-0.5 rounded bg-amber-100 px-1.5 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300">
              {serverName(id)}
              <button title="Togli l'accesso" onClick={() => void revokeAccess(id)}>
                <X className="size-3" />
              </button>
            </span>
          ))}
        </div>
      )}
      {c.mcp.length > 0 && (
        <div className="flex flex-wrap items-center gap-1 border-b border-zinc-200 px-3 py-1 text-[11px] dark:border-zinc-800">
          <span className="text-zinc-500">Server MCP:</span>
          {c.mcp.map((m) => (
            <span
              key={m.name}
              className={`rounded px-1.5 ${m.status === "connected" ? "bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300" : "bg-red-100 text-red-800 dark:bg-red-900/40 dark:text-red-300"}`}
              title={MCP_STATUS[m.status] ?? m.status}
            >
              {m.name}
              {m.status !== "connected" && ` · ${MCP_STATUS[m.status] ?? m.status}`}
            </span>
          ))}
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-auto px-3 py-2 select-text">
        {!c.items.length && (
          <div className="space-y-2 py-4 text-xs text-zinc-500">
            <p>Chiedi qualsiasi cosa: sui server e sui dati dei clienti, su come si fa qualcosa in Skipper, su un errore che hai davanti.</p>
            <ul className="list-disc space-y-0.5 pl-4">
              {["Quali server hanno job falliti nelle ultime 24 ore?", "Come faccio un dump di un database e lo ripristino su un altro?", "Perché questa query è lenta?", "Apri il terminale di shop-prod e prepara il comando per vedere lo spazio su disco"].map((q) => (
                <li key={q}>
                  <button className="text-left text-sky-600 hover:underline" onClick={() => void sendChat(q)}>
                    {q}
                  </button>
                </li>
              ))}
            </ul>
            <p>Legge i server con l'accesso degli agenti acceso; per gli altri ti chiede il permesso. Modifiche e comandi aspettano la tua approvazione, tranne gli strumenti dei tuoi server MCP (Impostazioni → Assistente → Server MCP).</p>
          </div>
        )}
        <ChatItems items={c.items} />
        {c.busy && c.items[c.items.length - 1]?.kind !== "assistant" && (
          <p className="flex items-center gap-2 py-1 text-xs text-zinc-500">
            <Loader2 className="size-3.5 animate-spin" /> {c.starting ? "Avvio Claude Code…" : "L'Assistente sta lavorando…"}
          </p>
        )}
        <div ref={bottom} />
      </div>
      <footer className="space-y-1 border-t border-zinc-200 p-2 dark:border-zinc-800">
        <div className="flex items-center gap-2 text-[11px] text-zinc-500">
          <label className="flex min-w-0 items-center gap-1" title="Insieme al messaggio viene mandato quello che hai davanti (la query e lo schema, le ultime righe del terminale, i log…)">
            <input type="checkbox" checked={c.useScreen} onChange={(e) => setUseScreen(e.target.checked)} />
            <span className="truncate">Manda la schermata{screen ? `: ${screen}` : ""}</span>
          </label>
          <span className="flex-1" />
          {c.busy ? (
            <button className="btn px-2 py-0.5 text-xs" onClick={stopChat} title="Ferma la risposta (Esc)">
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
          placeholder="Chiedi all'Assistente… (↩ invia, ⇧↩ a capo)"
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
    </aside>
  );
}
