/**
 * A «Node-RED» resource: its editor inside Skipper, as a web page of the server (created the
 * first time, then reused: zoom, saved logins, «Affianca» as for the other pages) on the
 * resource's fixed port of this computer; and the copies of the flows Skipper saved before its
 * deploys (approved proposals of the agents, restores), to undo one.
 */
import { useCallback, useEffect, useState } from "react";
import { ChevronDown, ChevronRight, Copy, ExternalLink, FlaskConical, History, Loader2, Maximize, Minimize, RotateCcw, RotateCw, ScrollText, Sparkles, Package, X } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { agentsAllowed, noderedApi, toAppError, type ConnectionConfig, type NodeRedCopy, type NodeRedCopyDiff, type NodeRedInfo } from "../../lib/api";
import { useAiContext } from "../../lib/aiContext";
import { useAiBlocked } from "../ai/AiButton";
import { openChat, setUseScreen } from "../ai/chatStore";
import { NodeRedDiff } from "../terminal/ProposalDialog";
import { usePaneSize } from "../../lib/colwidths";
import { confirmDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";
import { reloadWebPages, webApi, type WebPage } from "../../lib/webpages";
import { WebPageView } from "../web/WebPageView";
import { LogPanel } from "../sinlog/LogPanel";
import { serviceLabel, useNodeRedService } from "./service";
import { Modules } from "./Modules";
import { Tests } from "./Tests";
import { CopyFlow } from "./CopyFlow";

const errText = (e: unknown) => toAppError(e).message;
const same = (a: string, b: string) => a.replace(/\/$/, "") === b.replace(/\/$/, "");

/** Who made the deploy a copy was saved before (`by` is the actor of the production log). */
function author(by: string): string {
  if (by === "Ripristino") return "Ripristino di una copia";
  if (by === "Editor") return "Deploy dall'editor";
  if (by === "Fuori da Skipper") return "Deploy fuori da Skipper";
  if (by.startsWith("Assistente")) return "Modifica dell'Assistente";
  if (/claude code/i.test(by)) return "Modifica di Claude Code";
  return by.startsWith("Agente ") ? `Modifica dell'agente ${by.slice(7)}` : by;
}

export function NodeRedView({ conn }: { conn: ConnectionConfig }) {
  const [info, setInfo] = useState<NodeRedInfo | null>(null);
  const [page, setPage] = useState<WebPage | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** The panel on the right. */
  const [side, setSide] = useState<"copies" | "modules" | "tests" | "copy" | null>(null);
  const copiesOpen = side === "copies";
  const [closed, setClosed] = useState(false);
  /** The editor over the whole window, and the window full screen (back as it was on exit). */
  const [full, setFull] = useState(false);
  const [logOpen, setLogOpen] = useState(false);
  const logPane = usePaneSize("noderedLog", { axis: "y", def: 220, min: 90, max: 900, edge: "start", reserve: 200 });
  const svc = useNodeRedService(conn);
  const pane = usePaneSize("noderedCopies", { def: 320, min: 240, max: 640, edge: "start" });
  const aiBlocked = useAiBlocked(conn);
  const server = conn.serverName ?? "";
  // What the Assistente knows of this screen: which Node-RED, and how to read and change it.
  const ai = useAiContext(`Node-RED · ${server ? `${server} / ` : ""}${conn.name}`, () =>
    [
      `L'utente sta guardando l'editor di Node-RED della risorsa «${conn.name}» del server «${server}»${info?.version ? ` (Node-RED ${info.version})` : ""}.`,
      `Per leggere i flussi usa nodered_flows / nodered_flow / nodered_nodes con server="${server}" e resource="${conn.name}"; per cambiarli propose_nodered (l'utente approva in Skipper). Il flusso aperto nell'editor non è noto: se non è chiaro quale, chiedilo o cercalo per nome.`,
      conn.readOnly ? "La risorsa è in sola lettura: niente proposte." : "",
    ]
      .filter(Boolean)
      .join("\n"),
  );
  const ask = () => {
    // Clicks inside the editor (a native page) do not reach the interface: this makes Node-RED the screen the chat sees.
    ai.onPointerDownCapture();
    setUseScreen(true);
    openChat();
  };
  const aiOff = aiBlocked ?? (agentsAllowed(conn) ? null : "La risorsa non è disponibile agli agenti (impostazioni della risorsa)");

  useEffect(() => {
    let alive = true;
    (async () => {
      try {
        const i = await noderedApi.info(conn.id);
        if (!alive) return;
        setInfo(i);
        // The editor's page, made the first time: the page of this resource (not in the lists of
        // «Pagine web»), or the one made before it was marked so (same address and server).
        const pages = await webApi.list();
        let p = pages.find((x) => x.resourceId === conn.id) ?? pages.find((x) => !x.resourceId && same(x.url, i.url) && x.serverId === conn.serverId);
        const name = `${conn.serverName ? `${conn.serverName} · ` : ""}${conn.name}`;
        if (!p || p.resourceId !== conn.id || !same(p.url, i.url)) {
          p = await webApi.save({ ...(p ?? { name }), url: i.url, serverId: conn.serverId, resourceId: conn.id });
          await reloadWebPages();
        }
        if (alive) setPage(p);
      } catch (e) {
        if (alive) setError(errText(e));
      }
    })();
    return () => {
      alive = false;
    };
  }, [conn.id, conn.serverId, conn.serverName, conn.name]);

  useEffect(() => {
    if (!full) return;
    const w = getCurrentWindow();
    let was = true;
    void w
      .isFullscreen()
      .then((f) => {
        was = f;
        if (!f) return w.setFullscreen(true);
      })
      .catch(() => {});
    // Esc reaches Skipper only when the editor does not have the focus (Node-RED uses it too).
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented && !document.querySelector("[data-dialog]")) setFull(false);
    };
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("keydown", key);
      if (!was) void w.setFullscreen(false).catch(() => {});
    };
  }, [full]);

  return (
    // Full screen by an inline style, not the «fixed» class: the web page hides under anything
    // «.fixed» that covers it (WebPageView), and this layer holds it.
    <div className="flex h-full flex-col bg-white dark:bg-zinc-950" style={full ? { position: "fixed", inset: 0, zIndex: 40 } : undefined} {...ai}>
      <div className="flex shrink-0 items-center gap-2 border-b border-zinc-200 px-3 py-1 text-xs dark:border-zinc-800">
        {conn.nodered?.sandbox && !conn.production && <span className="rounded bg-violet-100 px-1 text-[10px] font-semibold text-violet-800 dark:bg-violet-950 dark:text-violet-300" title="Node-RED di prova: gli agenti modificano e provano i flussi senza chiedere l'approvazione">di prova</span>}
        <span className="min-w-0 flex-1 truncate text-zinc-500">
          {info ? (
            <>
              {info.version ? `Node-RED ${info.version}` : "Node-RED"} · {info.auth ? "con accesso: il primo login lo ricorda il gestore password" : "senza accesso"}
              {info.lastDeploy && <> · ultimo deploy visto {new Date(info.lastDeploy).toLocaleString("it", { dateStyle: "short", timeStyle: "short" })}</>} · <span className="font-mono">{info.url}</span>
            </>
          ) : error ? null : (
            "Mi collego…"
          )}
        </span>
        {info && (
          <button className="btn px-2 py-0.5 text-xs" onClick={() => void openUrl(info.url)} title="Apre l'editor nel browser (funziona finché la risorsa è connessa in Skipper)">
            <ExternalLink className="size-3.5" /> Browser
          </button>
        )}
        <button className="btn px-2 py-0.5 text-xs" disabled={!!aiOff} onClick={ask} title={aiOff ?? "Apre la chat dell'Assistente su questo Node-RED: legge i flussi e propone modifiche, che approvi tu"}>
          <Sparkles className="size-3.5" /> Assistente
        </button>
        {svc.service && (
          <>
            <button className={`btn px-2 py-0.5 text-xs ${logOpen ? "border-sky-500 text-sky-700 dark:text-sky-400" : ""}`} onClick={() => setLogOpen((v) => !v)} title={`Il log di Node-RED dal vivo (${serviceLabel(svc.service)})`}>
              <ScrollText className="size-3.5" /> Log
            </button>
            <button className="btn px-2 py-0.5 text-xs" disabled={svc.busy || !!conn.readOnly} onClick={() => void svc.restart()} title={conn.readOnly ? "Risorsa in sola lettura" : `Riavvia Node-RED (${serviceLabel(svc.service)})`}>
              {svc.busy ? <Loader2 className="size-3.5 animate-spin" /> : <RotateCw className="size-3.5" />} Riavvia
            </button>
          </>
        )}
        <button className={`btn px-2 py-0.5 text-xs ${copiesOpen ? "border-sky-500 text-sky-700 dark:text-sky-400" : ""}`} onClick={() => setSide((v) => (v === "copies" ? null : "copies"))} title="Le copie dei flussi salvate prima di ogni deploy: dall'editor, proposte approvate, ripristini">
          <History className="size-3.5" /> Copie dei flussi
        </button>
        <button className={`btn px-2 py-0.5 text-xs ${side === "modules" ? "border-sky-500 text-sky-700 dark:text-sky-400" : ""}`} onClick={() => setSide((v) => (v === "modules" ? null : "modules"))} title="I moduli della palette con gli aggiornamenti disponibili; installa o aggiorna">
          <Package className="size-3.5" /> Moduli
        </button>
        <button className={`btn px-2 py-0.5 text-xs ${side === "tests" ? "border-sky-500 text-sky-700 dark:text-sky-400" : ""}`} onClick={() => setSide((v) => (v === "tests" ? null : "tests"))} title="I test dei flussi salvati in Skipper: casi con messaggi in ingresso e uscite attese, eseguiti su una copia temporanea del flusso">
          <FlaskConical className="size-3.5" /> Test
        </button>
        <button className={`btn px-2 py-0.5 text-xs ${side === "copy" ? "border-sky-500 text-sky-700 dark:text-sky-400" : ""}`} onClick={() => setSide((v) => (v === "copy" ? null : "copy"))} title="Copia un flusso su un Node-RED di prova, per modificarlo e provarlo lì senza toccare questo">
          <Copy className="size-3.5" /> Copia su prova
        </button>
        <button className={`btn px-2 py-0.5 text-xs ${full ? "border-sky-500 text-sky-700 dark:text-sky-400" : ""}`} onClick={() => setFull((v) => !v)} title={full ? "Torna alle dimensioni della scheda (anche con Esc, se l'editor non ha il cursore)" : "Schermo intero: solo l'editor di Node-RED"}>
          {full ? <Minimize className="size-3.5" /> : <Maximize className="size-3.5" />} {full ? "Esci" : "Schermo intero"}
        </button>
      </div>
      <div className="flex min-h-0 flex-1">
        <div className="relative min-w-0 flex-1">
          {error && <p className="m-4 rounded-md bg-red-50 p-3 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
          {!error && !page && (
            <div className="flex h-full items-center justify-center text-zinc-500">
              <Loader2 className="size-5 animate-spin" />
            </div>
          )}
          {page && !closed && (
            <WebPageView page={page} servers={[{ id: conn.serverId, name: conn.serverName ?? "" }]} compact onClosed={() => setClosed(true)} />
          )}
          {page && closed && (
            <div className="flex h-full items-center justify-center">
              <button className="btn btn-primary" onClick={() => setClosed(false)}>
                Riapri l'editor
              </button>
            </div>
          )}
        </div>
        {side && (
          <div className="relative shrink-0 border-l border-zinc-200 dark:border-zinc-800" style={{ width: pane.size }}>
            {pane.handle}
            {side === "copies" ? <Copies conn={conn} onClose={() => setSide(null)} /> : side === "tests" ? <Tests conn={conn} onClose={() => setSide(null)} /> : side === "copy" ? <CopyFlow conn={conn} onClose={() => setSide(null)} /> : <Modules conn={conn} onClose={() => setSide(null)} onRestart={svc.service && !conn.readOnly ? () => void svc.restart() : null} />}
          </div>
        )}
      </div>
      {logOpen && svc.service && (
        <div className="relative shrink-0 border-t border-zinc-200 dark:border-zinc-800" style={{ height: logPane.size }}>
          {logPane.handle}
          <LogPanel
            conn={conn}
            source={svc.service.kind === "docker" ? { type: "docker", container: svc.service.name } : { type: "unit", unit: svc.service.name }}
            title={`Log di Node-RED · ${serviceLabel(svc.service)}`}
            onClose={() => setLogOpen(false)}
          />
        </div>
      )}
    </div>
  );
}

function Copies({ conn, onClose }: { conn: ConnectionConfig; onClose: () => void }) {
  const [list, setList] = useState<NodeRedCopy[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [shown, setShown] = useState<string | null>(null);
  const [diff, setDiff] = useState<NodeRedCopyDiff | "loading" | null>(null);
  const toggleDiff = (c: NodeRedCopy) => {
    if (shown === c.id) return setShown(null);
    setShown(c.id);
    setDiff("loading");
    noderedApi.copyDiff(conn.id, c.id).then(setDiff, (e) => {
      setDiff(null);
      notify(errText(e), "err");
    });
  };
  const load = useCallback(() => {
    noderedApi.copies(conn.id).then(setList, (e) => notify(errText(e), "err"));
  }, [conn.id]);
  useEffect(load, [load]);

  const restore = async (c: NodeRedCopy) => {
    const ok = await confirmDialog({
      title: "Ripristinare questa copia?",
      body: `I flussi di «${conn.name}» tornano come erano il ${new Date(c.at).toLocaleString("it")} (${c.flows} flussi, ${c.nodes} nodi) e vengono pubblicati subito. I flussi attuali diventano a loro volta una copia. Le password dei nodi (credenziali) restano quelle di adesso: le copie non le contengono.`,
      confirmLabel: "Ripristina e pubblica",
      danger: conn.production,
    });
    if (!ok) return;
    setBusy(c.id);
    try {
      await noderedApi.restore(conn.id, c.id);
      notify("Copia ripristinata: ricarica l'editor per vederla", "info");
      load();
    } catch (e) {
      notify(errText(e), "err");
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="flex h-full flex-col">
      <div className="flex shrink-0 items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <History className="size-4 text-zinc-500" />
        <span className="flex-1 text-sm font-medium">Copie dei flussi</span>
        <button className="rounded p-1 hover:bg-zinc-200 dark:hover:bg-zinc-800" onClick={onClose} title="Chiudi">
          <X className="size-4" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto p-2 text-sm">
        {list === null ? (
          <Loader2 className="m-3 size-4 animate-spin text-zinc-500" />
        ) : list.length === 0 ? (
          <p className="p-2 text-xs text-zinc-500">Nessuna copia: Skipper ne salva una a ogni deploy (dall'editor, proposte approvate degli agenti, ripristini), finché la risorsa è aperta in Skipper.</p>
        ) : (
          list.map((c) => (
            <div key={c.id} className="mb-2 rounded-md border border-zinc-200 p-2 dark:border-zinc-800">
              <div className="flex items-center gap-2">
                <span className="flex-1 text-xs font-medium tabular-nums">{new Date(c.at).toLocaleString("it")}</span>
                <button className="btn px-2 py-0.5 text-xs" disabled={!!busy || !!conn.readOnly} onClick={() => void restore(c)} title={conn.readOnly ? "Risorsa in sola lettura" : "Pubblica di nuovo questi flussi"}>
                  {busy === c.id ? <Loader2 className="size-3.5 animate-spin" /> : <RotateCcw className="size-3.5" />} Ripristina
                </button>
              </div>
              <p className="mt-1 text-xs text-zinc-500" title={`I flussi prima di questo deploy (${c.by})`}>
                Prima di: {author(c.by)} · {c.flows} flussi, {c.nodes} nodi
              </p>
              {c.reason && <p className="mt-1 text-xs whitespace-pre-wrap select-text">{c.reason}</p>}
              <button className="mt-1 flex items-center gap-1 text-xs text-sky-700 hover:underline dark:text-sky-400" onClick={() => toggleDiff(c)}>
                {shown === c.id ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />} Cosa è cambiato
              </button>
              {shown === c.id && <CopyChanges diff={diff} />}
            </div>
          ))
        )}
      </div>
    </div>
  );
}

/** The flows changed after a copy, flow by flow, as in the window of a proposal. */
function CopyChanges({ diff }: { diff: NodeRedCopyDiff | "loading" | null }) {
  if (diff === "loading") return <Loader2 className="m-2 size-4 animate-spin text-zinc-500" />;
  if (!diff) return null;
  return (
    <div className="mt-1 flex flex-col gap-1">
      {diff.withNow && <p className="text-[11px] text-zinc-500">Confronto con i flussi di adesso: comprende anche i deploy fatti dall'editor dopo.</p>}
      {diff.flows.length === 0 && <p className="text-xs text-zinc-500">Nessuna differenza.</p>}
      {diff.flows.map((f) => (
        <div key={f.id || "config"} className="rounded border border-zinc-200 dark:border-zinc-800">
          <p className="border-b border-zinc-200 px-2 py-0.5 text-xs font-medium dark:border-zinc-800">
            {f.label || "Nodi di configurazione"}
            <span className="ml-1 font-normal text-zinc-500">{f.status === "added" ? "· nuovo" : f.status === "removed" ? "· rimosso" : ""}</span>
          </p>
          <NodeRedDiff b={{ ...f }} />
        </div>
      ))}
    </div>
  );
}
