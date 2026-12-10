/**
 * Screen of a «Desktop remoto» resource. VNC is drawn here by noVNC, through the WebSocket bridge
 * of the backend (to the tunnel's port); RDP opens in Windows App with a `.rdp` file pointing at
 * the tunnel (the screen inside Skipper comes later).
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { BookOpen, ClipboardPaste, Copy, Expand, Eye, Loader2, Maximize, Minimize, RefreshCw, X } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { toAppError, type ConnectionConfig } from "../../lib/api";
import { notify } from "../../lib/notify";
import { showGuide } from "../../lib/help";
import { RdpView } from "./RdpView";
import { useZoom, useZoomKeys, ZoomMenu } from "./zoom";

export const desktopApi = {
  address: (id: string) => invoke<string>("desktop_address", { id }),
  wsUrl: (id: string) => invoke<string>("desktop_ws_url", { id }),
  vncPassword: (id: string) => invoke<string>("desktop_vnc_password", { id }),
  openRdp: (id: string) => invoke<string>("desktop_open_rdp", { id }),
  copyPassword: (id: string) => invoke<boolean>("desktop_copy_password", { id }),
  rdpStats: (id: string) => invoke<{ tpkt: number; fastpath: number; updates: number[]; broken: boolean }>("desktop_rdp_stats", { id }),
  rdpSession: (id: string) => invoke<{ proxyUrl: string; token: string; destination: string; username: string; domain: string; password: string }>("desktop_rdp_session", { id }),
};

export const errText = (e: unknown) => toAppError(e).message;
const err = errText;

export const GUIDE_ID = "desktop-remoto";
const GUIDE_SEEN = "skipper:guide-desktop-remoto-seen";

/** «Guida» button of the screens' bars: the step-by-step guide (docs/guide/desktop-remoto.md). */
export function GuideButton() {
  return (
    <button className="btn px-2 py-0.5 text-xs border-sky-500 text-sky-700 dark:text-sky-400" onClick={() => showGuide(GUIDE_ID)} title="Guida passo passo: collegarsi, appunti, file da e verso il PC">
      <BookOpen className="size-3.5" /> Guida
    </button>
  );
}

/** Full screen of the screen's pane: the button turns into «Riduci» while it is full screen. */
export function FullscreenButton({ target }: { target: React.RefObject<HTMLElement | null> }) {
  const [full, setFull] = useState(false);
  useEffect(() => {
    const sync = () => setFull(!!document.fullscreenElement && document.fullscreenElement === target.current);
    document.addEventListener("fullscreenchange", sync);
    document.addEventListener("webkitfullscreenchange", sync);
    return () => {
      document.removeEventListener("fullscreenchange", sync);
      document.removeEventListener("webkitfullscreenchange", sync);
    };
  }, [target]);
  const toggle = () => {
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    else void target.current?.requestFullscreen().catch(() => {});
  };
  return (
    <button className={`btn px-2 py-0.5 text-xs ${full ? "border-sky-500 text-sky-700 dark:text-sky-400" : ""}`} onClick={toggle} title={full ? "Torna alle dimensioni della scheda (anche con Esc)" : "Schermo intero (Esc o di nuovo questo pulsante per uscire)"}>
      {full ? (
        <>
          <Minimize className="size-3.5" /> Riduci
        </>
      ) : (
        <Maximize className="size-3.5" />
      )}
    </button>
  );
}

export function DesktopView({ conn }: { conn: ConnectionConfig }) {
  // The first time a remote desktop is opened: a strip pointing at the guide (until closed).
  const [hint, setHint] = useState(() => {
    try {
      return !localStorage.getItem(GUIDE_SEEN);
    } catch {
      return false;
    }
  });
  const dismiss = () => {
    setHint(false);
    try {
      localStorage.setItem(GUIDE_SEEN, "1");
    } catch {
      /* not remembered */
    }
  };
  return (
    <div className="flex h-full flex-col">
      {hint && (
        <div className="flex shrink-0 items-center gap-2 border-b border-sky-200 bg-sky-50 px-3 py-1.5 text-sm text-sky-900 dark:border-sky-900 dark:bg-sky-950/40 dark:text-sky-200">
          <BookOpen className="size-4 shrink-0" />
          <span className="min-w-0 flex-1">Prima volta con il desktop remoto? La guida passo passo spiega come collegarti, copiare testo e mandare o ricevere file.</span>
          <button className="btn btn-primary px-2 py-0.5 text-xs" onClick={() => (showGuide(GUIDE_ID), dismiss())}>
            Apri la guida
          </button>
          <button className="rounded p-1 hover:bg-sky-100 dark:hover:bg-sky-900" onClick={dismiss} title="Chiudi: la guida resta nel pulsante «Guida» della barra">
            <X className="size-4" />
          </button>
        </div>
      )}
      <div className="min-h-0 flex-1">{conn.kind === "vnc" ? <VncView conn={conn} /> : <RdpView conn={conn} />}</div>
    </div>
  );
}

async function copyText(text: string, what: string) {
  try {
    await navigator.clipboard.writeText(text);
    notify(`${what} copiato`, "info", { key: "desktop-copy" });
  } catch (e) {
    notify(err(e), "err");
  }
}

// ---------- VNC: noVNC ----------

type RfbT = InstanceType<typeof import("@novnc/novnc").default>;
type State = { s: "connecting" } | { s: "connected"; name: string } | { s: "error"; msg: string; details?: string[] } | { s: "closed" };

/** A screen that has not connected after this long shows how far it got. */
const CONNECT_TIMEOUT_MS = 20_000;

/**
 * noVNC's log while a screen connects (protocol version, security types offered, errors):
 * shown under the error when it does not connect. noVNC binds console.* when its level is set,
 * so wrappers are put in place just for that call.
 */
const vncLog: string[] = [];
function logLine(line: string) {
  vncLog.push(`${new Date().toLocaleTimeString("it")} ${line}`);
  if (vncLog.length > 60) vncLog.splice(0, vncLog.length - 60);
}
async function captureNovncLog(level: "debug" | "warn") {
  const { __initLogging: initLogging } = await import("@novnc/novnc");
  const c = window.console;
  const saved = { debug: c.debug, info: c.info, warn: c.warn, error: c.error };
  const wrap = (orig: (...a: unknown[]) => void, keep: boolean) => (...a: unknown[]) => {
    logLine(a.map((x) => (typeof x === "string" ? x : x instanceof Error ? x.message : JSON.stringify(x))).join(" ").slice(0, 300));
    if (keep) orig.apply(c, a);
  };
  c.debug = wrap(saved.debug, false);
  c.info = wrap(saved.info, false);
  c.warn = wrap(saved.warn, true);
  c.error = wrap(saved.error, true);
  try {
    initLogging(level);
  } finally {
    Object.assign(c, saved);
  }
}

function VncView({ conn }: { conn: ConnectionConfig }) {
  const box = useRef<HTMLDivElement>(null);
  const outer = useRef<HTMLDivElement>(null);
  const rfb = useRef<RfbT | null>(null);
  const [state, setState] = useState<State>({ s: "connecting" });
  const [zoom, setZoom] = useZoom(conn.id);
  // The screen starts with mouse and keyboard active (also in production): «Solo visione» on request.
  const [viewOnly, setViewOnly] = useState(false);
  const [remoteClip, setRemoteClip] = useState("");
  const [round, setRound] = useState(0);
  const [addr, setAddr] = useState<string | null>(null);
  const opts = useRef({ zoom, viewOnly });
  opts.current = { zoom, viewOnly };

  useEffect(() => {
    desktopApi.address(conn.id).then(setAddr, () => {});
  }, [conn.id]);

  useEffect(() => {
    let live = true;
    let r: RfbT | null = null;
    let connected = false;
    setState({ s: "connecting" });
    vncLog.length = 0;
    // Errors inside noVNC's async steps (e.g. the crypto of RealVNC's RA2) would leave it «connecting».
    const onRejection = (e: PromiseRejectionEvent) => logLine(`errore: ${err(e.reason)}`);
    window.addEventListener("unhandledrejection", onRejection);
    const timer = window.setTimeout(() => {
      if (!live || connected) return;
      setState({ s: "error", msg: `Lo schermo non si è collegato in ${CONNECT_TIMEOUT_MS / 1000} secondi.`, details: [...vncLog] });
      try {
        r?.disconnect();
      } catch {
        /* already closed */
      }
    }, CONNECT_TIMEOUT_MS);
    (async () => {
      try {
        logLine("carico il visore VNC");
        const [{ default: RFB }, url] = await Promise.all([import("@novnc/novnc"), desktopApi.wsUrl(conn.id), captureNovncLog("debug").catch((e) => logLine(`log di noVNC non disponibile: ${err(e)}`))]);
        if (!live || !box.current) return;
        if (typeof RFB !== "function") throw new Error("il visore VNC (noVNC) non si è caricato: riavvia Skipper e riprova");
        logLine(`apro il ponte ${url.replace(/\/[0-9a-f]{32}$/, "/…")}`);
        // Our own WebSocket (noVNC accepts one): its steps go in the log.
        const ws = new WebSocket(url, ["binary"]);
        let first = true;
        ws.addEventListener("open", () => logLine("ponte aperto, aspetto il server VNC"));
        ws.addEventListener("message", (e: MessageEvent) => {
          if (!first) return;
          first = false;
          const d = e.data instanceof ArrayBuffer ? new Uint8Array(e.data) : null;
          logLine(`primi dati dal device: ${d ? JSON.stringify(String.fromCharCode(...d.slice(0, 12))) : typeof e.data}`);
        });
        ws.addEventListener("error", () => logLine("errore del ponte WebSocket"));
        ws.addEventListener("close", (e: CloseEvent) => logLine(`ponte chiuso (codice ${e.code}${e.reason ? `, ${e.reason}` : ""})`));
        r = new RFB(box.current, ws);
        rfb.current = r;
        // Zoom: noVNC's own scaling keeps the proportions for «Adatta»; a percentage is set on its
        // display (which also maps the mouse), kept after every resolution change of the server.
        const internal = r as unknown as { _updateScale: () => void; _display: { scale: number }; _fixScrollbars?: () => void };
        const updateScale = internal._updateScale.bind(r);
        internal._updateScale = () => {
          const z = opts.current.zoom;
          if (z === "fit") return updateScale();
          internal._display.scale = z;
          internal._fixScrollbars?.();
        };
        r.background = "transparent";
        r.clipViewport = false;
        r.scaleViewport = opts.current.zoom === "fit";
        r.viewOnly = opts.current.viewOnly;
        r.focusOnClick = true;
        // The name comes with the server's init, before «connect».
        let name = "";
        r.addEventListener("desktopname", (e: CustomEvent<{ name: string }>) => {
          name = e.detail.name;
          if (live) setState((st) => (st.s === "connected" ? { s: "connected", name } : st));
        });
        r.addEventListener("connect", () => {
          connected = true;
          // Connected: noVNC back to warnings only (its debug lines are many while the screen moves).
          void captureNovncLog("warn").catch(() => {});
          if (live) setState({ s: "connected", name });
        });
        // RealVNC (RA2 security): noVNC waits for the server's key to be approved. The connection
        // already runs inside the SSH tunnel to the customer's server, so it is accepted.
        r.addEventListener("serververification", () => {
          logLine("server con cifratura RSA-AES (RealVNC): chiave del server accettata");
          r?.approveServer();
        });
        r.addEventListener("credentialsrequired", (e: CustomEvent<{ types: string[] }>) => {
          void desktopApi.vncPassword(conn.id).then(
            (password) => {
              if (!password) {
                setState({ s: "error", msg: "Il server VNC chiede una password: salvala nella risorsa (Modifica)" });
                r?.disconnect();
                return;
              }
              if (e.detail.types.includes("username") && !conn.username) {
                setState({ s: "error", msg: "Il server VNC chiede anche un utente: scrivilo nella risorsa (Modifica)" });
                r?.disconnect();
                return;
              }
              r?.sendCredentials({ password, username: conn.username });
            },
            (x) => live && setState({ s: "error", msg: err(x) }),
          );
        });
        r.addEventListener("securityfailure", (e: CustomEvent<{ status: number; reason?: string }>) => {
          if (live) setState({ s: "error", msg: `Accesso rifiutato: ${e.detail.reason || "password errata?"}` });
        });
        r.addEventListener("clipboard", (e: CustomEvent<{ text: string }>) => live && setRemoteClip(e.detail.text));
        r.addEventListener("disconnect", (e: CustomEvent<{ clean: boolean }>) => {
          if (!live) return;
          rfb.current = null;
          setState((st) => (st.s === "error" ? st : e.detail.clean ? { s: "closed" } : { s: "error", msg: "La connessione al device si è interrotta", details: connected ? undefined : [...vncLog] }));
        });
      } catch (e) {
        if (live) setState({ s: "error", msg: err(e) });
      }
    })();
    return () => {
      live = false;
      window.clearTimeout(timer);
      window.removeEventListener("unhandledrejection", onRejection);
      try {
        r?.disconnect();
      } catch {
        /* already closed */
      }
      rfb.current = null;
    };
  }, [conn.id, conn.username, round]);

  useEffect(() => {
    const r = rfb.current;
    if (!r) return;
    r.clipViewport = false;
    r.scaleViewport = zoom === "fit";
    (r as unknown as { _updateScale: () => void })._updateScale();
  }, [zoom, state.s]);
  const fitScale = useCallback(() => {
    const c = box.current?.querySelector("canvas");
    const b = box.current?.getBoundingClientRect();
    return c && b && c.width && c.height ? Math.min(b.width / c.width, b.height / c.height) : 1;
  }, []);
  useZoomKeys(outer, zoom, setZoom, fitScale);
  useEffect(() => {
    if (rfb.current) rfb.current.viewOnly = viewOnly;
  }, [viewOnly, state.s]);

  const sendClipboard = useCallback(async () => {
    try {
      const text = await navigator.clipboard.readText();
      rfb.current?.clipboardPasteFrom(text);
      notify("Testo degli appunti mandato al device: incollalo lì", "info", { key: "desktop-copy" });
    } catch (e) {
      notify(err(e), "err");
    }
  }, []);

  const connected = state.s === "connected";
  return (
    <div ref={outer} className="flex h-full flex-col bg-zinc-900">
      <div className="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-zinc-200 bg-white px-3 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-950">
        <span className="flex min-w-0 items-center gap-1.5 truncate text-zinc-500">
          <span className={`inline-block size-1.5 shrink-0 rounded-full ${connected ? "bg-emerald-500" : state.s === "connecting" ? "bg-zinc-400" : "bg-red-600"}`} />
          {state.s === "connecting" ? "collegamento…" : connected ? state.name || "collegato" : state.s === "closed" ? "chiuso" : "non collegato"}
        </span>
        <div className="flex-1" />
        <button className={`btn px-2 py-0.5 text-xs ${viewOnly ? "border-amber-500 text-amber-700 dark:text-amber-400" : ""}`} onClick={() => setViewOnly(!viewOnly)} title={viewOnly ? "Solo visione: mouse e tastiera non arrivano al device. Clic per comandarlo" : "Mouse e tastiera arrivano al device. Clic per guardare soltanto"}>
          <Eye className="size-3.5" /> {viewOnly ? "Solo visione" : "Comandi attivi"}
        </button>
        <ZoomMenu zoom={zoom} onZoom={setZoom} />
        <button className="btn px-2 py-0.5 text-xs" disabled={!connected || viewOnly} onClick={() => rfb.current?.sendCtrlAltDel()} title="Manda Ctrl+Alt+Canc al device">
          Ctrl+Alt+Canc
        </button>
        <button className="btn px-2 py-0.5 text-xs" disabled={!connected || viewOnly} onClick={() => void sendClipboard()} title="Manda al device il testo degli appunti di questo computer">
          <ClipboardPaste className="size-3.5" /> Appunti
        </button>
        {remoteClip && (
          <button className="btn px-2 py-0.5 text-xs" onClick={() => void copyText(remoteClip, "Testo del device")} title={`Copia l'ultimo testo copiato sul device: ${remoteClip.slice(0, 80)}`}>
            <Copy className="size-3.5" /> Testo dal device
          </button>
        )}
        <FullscreenButton target={outer} />
        <button className="btn px-2 py-0.5 text-xs" onClick={() => setRound((n) => n + 1)} title="Ricollega lo schermo">
          <RefreshCw className="size-3.5" />
        </button>
        {addr && (
          <button className="btn px-2 py-0.5 text-xs" onClick={() => void openUrl(`vnc://${addr}`)} title={`Apre ${addr} in Condivisione schermo di macOS`}>
            <Expand className="size-3.5" /> Condivisione schermo
          </button>
        )}
        <GuideButton />
      </div>
      <div className="relative min-h-0 flex-1">
        <div ref={box} className={`absolute inset-0 ${connected ? "bg-white dark:bg-black" : ""}`} />
        {!connected && (
          <div className="absolute inset-0 flex items-center justify-center p-6 text-center text-sm text-zinc-300">
            {state.s === "connecting" ? (
              <span className="flex items-center gap-2">
                <Loader2 className="size-4 animate-spin" /> Collegamento allo schermo…
              </span>
            ) : (
              <div className="max-w-2xl">
                <p className="select-text">{state.s === "error" ? state.msg : "Lo schermo è chiuso."}</p>
                {state.s === "error" && state.details && state.details.length > 0 && (
                  <details open className="mt-3 text-left">
                    <summary className="cursor-pointer text-xs text-zinc-400">Dettagli del collegamento</summary>
                    <pre className="mt-2 max-h-72 overflow-auto rounded bg-black/40 p-2 text-[11px] leading-snug whitespace-pre-wrap select-text">{state.details.join("\n")}</pre>
                  </details>
                )}
                <button className="btn mt-3" onClick={() => setRound((n) => n + 1)}>
                  <RefreshCw className="size-4" /> Ricollega
                </button>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
