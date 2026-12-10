/**
 * Windows remote desktop drawn in Skipper by IronRDP's web client (WASM, loaded only here). It
 * reaches the PC through the backend bridge, which speaks RDCleanPath: X.224 and TLS with the PC
 * are done there, NLA and the session here. Windows App stays as a fallback.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ClipboardCopy, Download, ExternalLink, Eye, Info, FolderInput, FolderSearch, KeyRound, Loader2, RefreshCw, Upload } from "lucide-react";
import type { ConnectionConfig } from "../../lib/api";
import { notify } from "../../lib/notify";
import { desktopApi, errText, FullscreenButton, GuideButton } from "./DesktopView";
import { useRdpFiles, type DesktopPlacer } from "./rdpFiles";
import { rdpBridge, type RdpBridge } from "./rdpClipboard";
import { useZoom, useZoomKeys, ZoomMenu } from "./zoom";
import { drawRemoteCursor, type BridgeShape, type CursorStats } from "./remoteCursor";
import { invoke } from "@tauri-apps/api/core";

type UI = import("@devolutions/iron-remote-desktop").UserInteraction;
type State = { s: "connecting" } | { s: "connected" } | { s: "error"; msg: string; details?: string[] } | { s: "closed"; reason: string };

const CONNECT_TIMEOUT_MS = 30_000;
/** ScreenScale of the web component. */
const SCALE_REAL = 3;

/** The RDP engine's warnings and errors (it logs to the console), for the «ⓘ» panel. */
const engineLog: string[] = [];
function captureEngineLog() {
  const c = window.console;
  for (const k of ["warn", "error"] as const) {
    const orig = c[k].bind(c);
    c[k] = (...a: unknown[]) => {
      const text = a.map((x) => (typeof x === "string" ? x : String(x))).join(" ");
      if (/ironrdp|iron-remote|wasm/i.test(text)) {
        engineLog.push(`${new Date().toLocaleTimeString("it")} ${text.trim().slice(0, 240)}`);
        if (engineLog.length > 30) engineLog.splice(0, engineLog.length - 30);
      }
      orig(...a);
    };
  }
}

let wasmReady: Promise<typeof import("@devolutions/iron-remote-desktop-rdp")> | null = null;
/** The RDP engine (WASM) and the web component, loaded once. */
function loadIronRdp() {
  wasmReady ??= (async () => {
    captureEngineLog();
    const [rdp] = await Promise.all([import("@devolutions/iron-remote-desktop-rdp"), import("@devolutions/iron-remote-desktop")]);
    await rdp.init("WARN");
    return rdp;
  })();
  wasmReady.catch(() => (wasmReady = null));
  return wasmReady;
}

const even = (n: number) => n - (n % 2);

/** This Mac's screen (points), the PC's resolution the first time: even width, at least 1024×768. */
function macScreen() {
  return { width: even(Math.max(1024, window.screen.width)), height: Math.max(768, window.screen.height) };
}
const resKey = (connId: string) => `skipper:rdp-res:${connId}`;
function savedResolution(connId: string): { width: number; height: number } | null {
  try {
    const v = JSON.parse(localStorage.getItem(resKey(connId)) ?? "null");
    return v && v.width >= 640 && v.height >= 480 ? { width: even(v.width), height: v.height } : null;
  } catch {
    return null;
  }
}
function saveResolution(connId: string, size: { width: number; height: number }) {
  try {
    localStorage.setItem(resKey(connId), JSON.stringify(size));
  } catch {
    /* not remembered */
  }
}

/**
 * The component's elements fill the box Skipper sizes: its own sizing (inline styles from its
 * «fit»/«real» code, measured on the whole window) is overridden, so the desktop is never
 * stretched and the mouse maps through the canvas's real rectangle.
 */
function sizeToBox(el: HTMLElement) {
  const root = el.shadowRoot;
  if (!root || root.querySelector("style[data-skipper-box]")) return;
  const st = document.createElement("style");
  st.dataset.skipperBox = "";
  st.textContent = `
    :host { display: block !important; width: 100% !important; height: 100% !important; }
    :host > div, .screen-wrapper, .screen-viewer {
      display: block !important; position: relative !important; width: 100% !important; height: 100% !important;
      min-width: 0 !important; min-height: 0 !important; max-width: none !important; max-height: none !important;
      overflow: hidden !important; flex: none !important; transform: none !important;
    }
    canvas { display: block !important; width: 100% !important; height: 100% !important; }
  `;
  root.appendChild(st);
}

/** Resolves true once `el` has a real size (its tab is shown), false if cancelled. */
function waitForSize(el: HTMLElement): { ready: Promise<boolean>; cancel: () => void } {
  let cancel = () => {};
  const ready = new Promise<boolean>((resolve) => {
    const big = () => {
      const r = el.getBoundingClientRect();
      return r.width >= 200 && r.height >= 200;
    };
    if (big()) return resolve(true);
    const ro = new ResizeObserver(() => {
      if (!big()) return;
      ro.disconnect();
      resolve(true);
    });
    ro.observe(el);
    cancel = () => {
      ro.disconnect();
      resolve(false);
    };
  });
  return { ready, cancel: () => cancel() };
}

/** IronError → a message: what went wrong, in the terms of the resource. */
function ironMessage(e: unknown): string {
  const x = e as { kind?: () => number; backtrace?: () => string; rdcleanpathDetails?: () => { httpStatusCode?: number; wsaErrorCode?: number; tlsAlertCode?: number } | undefined };
  if (typeof x?.kind !== "function") return errText(e);
  const d = x.rdcleanpathDetails?.();
  switch (x.kind()) {
    case 1:
      return "Password errata: correggila nella risorsa (Modifica)";
    case 2:
      return "Accesso non riuscito: utente o password sbagliati, o l'utente non può collegarsi al desktop remoto";
    case 3:
      return "Accesso negato: l'utente non ha il permesso di usare il desktop remoto su questo PC";
    case 4:
      if (d?.wsaErrorCode) return "Il PC non risponde sulla porta del desktop remoto";
      if (d?.tlsAlertCode) return "La connessione cifrata con il PC non è riuscita: il PC accetta solo la vecchia sicurezza RDP? Usa Windows App";
      if (d?.httpStatusCode === 403) return "Il ponte ha rifiutato la connessione: riapri la risorsa";
      return "Il ponte verso il PC non è riuscito a collegarsi";
    case 5:
      return "Il ponte verso il PC non risponde: riapri la risorsa";
    case 6:
      return "Il PC chiede un tipo di sicurezza che questo visore non usa (per esempio solo la vecchia sicurezza RDP): usa Windows App";
    default: {
      const bt = x.backtrace?.() ?? "";
      return bt ? `Errore del desktop remoto: ${bt.split("\n")[0]}` : "Errore del desktop remoto";
    }
  }
}

export function RdpView({ conn }: { conn: ConnectionConfig }) {
  /** The box of the remote screen: sized by Skipper (desktop × zoom), inside the scroller. */
  const host = useRef<HTMLDivElement>(null);
  /** The tab's screen area: scrolls when the zoomed screen is bigger; its background makes the bands. */
  const scroller = useRef<HTMLDivElement>(null);
  const outer = useRef<HTMLDivElement>(null);
  const ui = useRef<UI | null>(null);
  const [state, setState] = useState<State>({ s: "connecting" });
  const [zoom, setZoom] = useZoom(conn.id);
  // The screen starts with mouse and keyboard active (also in production): «Solo visione» on request.
  const [viewOnly, setViewOnly] = useState(false);
  const [round, setRound] = useState(0);
  const [busy, setBusy] = useState(false);
  /** Files sent to the PC are pasted on its Desktop (not in «Solo visione»: it would be keys sent to the PC). */
  const desktop = useMemo<DesktopPlacer>(
    () => ({
      place: (signal) => (bridge.current ? bridge.current.toDesktop(signal) : Promise.reject(new Error("non collegato"))),
      close: (touched) => bridge.current?.closeDesktop(touched),
    }),
    [],
  );
  const files = useRdpFiles(conn.id, scroller, state.s === "connected", viewOnly ? undefined : desktop);
  /** Clipboard, ⌘ as Ctrl and files on the Desktop (rdpClipboard.ts). */
  const bridge = useRef<RdpBridge | null>(null);
  /** What the bridge did (clipboard, files), for the «ⓘ» panel. */
  const diag = useRef<string[]>([]);
  /** The desktop size asked of the PC (fixed: it changes only from the zoom menu). */
  const sentSize = useRef<{ width: number; height: number } | null>(null);
  const filesRef = useRef(files);
  filesRef.current = files;

  useEffect(() => {
    let live = true;
    let connected = false;
    const log: string[] = [];
    const line = (s: string) => log.push(`${new Date().toLocaleTimeString("it")} ${s}`);
    setState({ s: "connecting" });
    const el = document.createElement("iron-remote-desktop") as HTMLElement & { module?: unknown };
    let timer: number | undefined;
    let stopWaiting = () => {};
    let noteKey: ((e: KeyboardEvent) => void) | null = null;
    diag.current = [];
    (async () => {
      try {
        // A hidden tab (another one in front, a session restored at start) measures 0: the PC would
        // get the smallest desktop and Windows would stretch its open windows to fill it. The
        // session starts once the tab is shown.
        const shown = waitForSize(scroller.current!);
        stopWaiting = shown.cancel;
        if (!(await shown.ready) || !live || !host.current) return;
        timer = window.setTimeout(() => {
          if (live && !connected) setState({ s: "error", msg: `Il desktop remoto non si è collegato in ${CONNECT_TIMEOUT_MS / 1000} secondi.`, details: [...log] });
        }, CONNECT_TIMEOUT_MS);
        line("carico il visore RDP");
        const [rdp, s] = await Promise.all([loadIronRdp(), desktopApi.rdpSession(conn.id)]);
        if (!live || !host.current) return;
        line(`ponte pronto, collego ${s.destination}${s.username ? ` come ${s.domain ? `${s.domain}\\` : ""}${s.username}` : ""}`);
        const br = rdpBridge(
          rdp.Backend,
          () => filesRef.current.isSending(),
          (t) => {
            diag.current.push(`${new Date().toLocaleTimeString("it")} ${t}`);
            if (diag.current.length > 40) diag.current.splice(0, diag.current.length - 40);
          },
          { fromMac: (paths) => filesRef.current.sendPaths(paths, false), replaced: () => filesRef.current.replaced() },
        );
        bridge.current = br;
        el.module = br.backend;
        // Ctrl on the screen: the Mac's clipboard goes first, a Ctrl+V may follow.
        noteKey = (e: KeyboardEvent) => host.current?.contains(document.activeElement) && br.noteKey(e);
        window.addEventListener("keydown", noteKey);
        // The component's own «fit» measures the whole window, not the tab: Skipper sizes the box
        // (desktop × zoom) and the component just fills it (sizeToBox).
        el.setAttribute("scale", "real");
        el.setAttribute("flexcenter", "false");
        el.setAttribute("verbose", "false");
        el.style.display = "block";
        el.style.width = "100%";
        el.style.height = "100%";
        el.addEventListener("ready", (ev) => {
          const u = (ev as CustomEvent<{ irgUserInteraction: UI }>).detail.irgUserInteraction;
          ui.current = u;
          u.onWarningCallback((w) => {
            line(`avviso: ${w}`);
            br.log(`avviso del visore: ${w}`);
          });
          // Clipboard in manual mode (the automatic one reads navigator.clipboard, refused by
          // WKWebView without a gesture): the bridge moves it both ways, see rdpClipboard.ts.
          u.setEnableClipboard(true);
          u.setEnableAutoClipboard(false);
          // Files through the RDP clipboard: registered before connecting.
          const ft = new rdp.RdpFileTransferProvider({ chunkSize: 64 * 1024 });
          // Its .d.ts marks the upload hooks private; the web component wraps them as its interface expects.
          u.enableFileTransfer(ft as unknown as Parameters<UI["enableFileTransfer"]>[0]);
          filesRef.current.attach(ft);
          // The PC keeps a fixed resolution (the last one chosen for it, else this Mac's screen):
          // its windows do not move between connections or when the tab changes size.
          const size = savedResolution(conn.id) ?? macScreen();
          sentSize.current = size;
          const cfg = u
            .configBuilder()
            .withUsername(s.username)
            .withPassword(s.password)
            .withServerDomain(s.domain)
            .withDestination(s.destination)
            .withProxyAddress(s.proxyUrl)
            .withAuthToken(s.token)
            .withDesktopSize(size)
            .withExtension(rdp.displayControl(true))
            .build();
          line(`apro la sessione ${size.width}×${size.height}`);
          u.connect(cfg).then(
            async (info) => {
              connected = true;
              if (!live) return u.shutdown();
              line("collegato");
              u.setVisibility(true);
              u.setScale(SCALE_REAL);
              sizeToBox(el);
              setState({ s: "connected" });
              void br.toPc("collegamento");
              const end = await info.run().catch((e: unknown) => ({ reason: () => ironMessage(e) }));
              if (live) setState({ s: "closed", reason: end.reason() });
            },
            (e: unknown) => {
              line(`errore: ${ironMessage(e)}`);
              if (live) setState({ s: "error", msg: ironMessage(e), details: [...log] });
            },
          );
        });
        host.current.appendChild(el);
      } catch (e) {
        if (live) setState({ s: "error", msg: errText(e), details: [...log] });
      }
    })();
    return () => {
      live = false;
      stopWaiting();
      window.clearTimeout(timer);
      try {
        ui.current?.shutdown();
      } catch {
        /* already closed */
      }
      ui.current = null;
      bridge.current = null;
      if (noteKey) {
        window.removeEventListener("keydown", noteKey);
      }
      filesRef.current.detach();
      el.remove();
    };
  }, [conn.id, round]);

  // The screen box: desktop × zoom («Adatta»: the whole desktop in the tab, proportions kept).
  const [desk, setDesk] = useState<{ w: number; h: number } | null>(null);
  const [area, setArea] = useState<{ w: number; h: number }>({ w: 0, h: 0 });
  useEffect(() => {
    const sc = scroller.current;
    if (!sc) return;
    const ro = new ResizeObserver(() => setArea({ w: sc.clientWidth, h: sc.clientHeight }));
    ro.observe(sc);
    return () => ro.disconnect();
  }, []);
  useEffect(() => {
    if (state.s !== "connected") return;
    const c = host.current?.querySelector("iron-remote-desktop")?.shadowRoot?.querySelector("canvas");
    if (!c) return;
    const read = () => c.width > 0 && c.height > 0 && setDesk({ w: c.width, h: c.height });
    read();
    const mo = new MutationObserver(read);
    mo.observe(c, { attributes: true, attributeFilter: ["width", "height"] });
    return () => mo.disconnect();
  }, [state.s, round]);
  const fitScale = useCallback(() => (desk && area.w > 0 && area.h > 0 ? Math.min(area.w / desk.w, area.h / desk.h) : 1), [desk, area]);
  const z = zoom === "fit" ? fitScale() : zoom;
  const box = desk ? { width: Math.max(1, Math.floor(desk.w * z)), height: Math.max(1, Math.floor(desk.h * z)) } : undefined;
  useZoomKeys(outer, zoom, setZoom, fitScale);

  /** A new resolution for the PC (from the zoom menu), remembered for this resource. */
  const setResolution = (size: { width: number; height: number }) => {
    sentSize.current = size;
    saveResolution(conn.id, size);
    ui.current?.resize(size.width, size.height);
  };
  const tabSize = () => ({ width: even(Math.max(640, area.w)), height: Math.max(480, area.h) });

  // Read-only: a layer over the screen takes mouse and keyboard focus away from it.
  useEffect(() => {
    if (viewOnly && host.current?.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
    if (viewOnly) ui.current?.setVisibility(true);
  }, [viewOnly]);

  // The Mac's clipboard goes to the PC when the screen takes the focus (a click on it, or back to
  // Skipper with the screen focused): copy on the Mac, paste on the PC.
  useEffect(() => {
    const h = host.current;
    if (state.s !== "connected" || !h) return;
    const toPc = () => void bridge.current?.toPc("focus sullo schermo");
    const onWindow = () => h.contains(document.activeElement) && toPc();
    // Focus moved elsewhere in Skipper (a shortcut, another tab): the engine no longer sees the
    // keyups, so ⌘ (Ctrl on the PC) and the rest are released now.
    const release = () => {
      bridge.current?.release();
    };
    h.addEventListener("focusin", toPc);
    h.addEventListener("focusout", release);
    window.addEventListener("focus", onWindow);
    return () => {
      h.removeEventListener("focusin", toPc);
      h.removeEventListener("focusout", release);
      window.removeEventListener("focus", onWindow);
    };
  }, [state.s, round]);

  const run = async (f: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await f();
    } catch (e) {
      notify(errText(e), "err");
    } finally {
      setBusy(false);
    }
  };

  // The PC's pointer shapes drawn by Skipper (resize arrows and the rest): see remoteCursor.ts.
  const layer = useRef<HTMLDivElement>(null);
  const [cursor, setCursor] = useState<CursorStats | null>(null);
  useEffect(() => {
    if (state.s !== "connected" || !host.current || !layer.current) return;
    setCursor(null);
    const rc = drawRemoteCursor(host.current, layer.current, setCursor);
    // The shapes the bridge reads from the PC (the engine does not pass them on): asked one after
    // the other, each answer as soon as the PC sends a new one.
    let live = true;
    void (async () => {
      let after = 0;
      while (live) {
        try {
          const s = await invoke<BridgeShape>("desktop_cursor", { id: conn.id, after });
          if (!live) break;
          if (s.seq > after) {
            after = s.seq;
            rc.show(s);
          }
        } catch {
          await new Promise((r) => setTimeout(r, 2000));
        }
      }
    })();
    return () => {
      live = false;
      rc.stop();
    };
  }, [state.s, round, conn.id]);

  const connected = state.s === "connected";

  // «ⓘ»: what the screen knows (cursor shapes from the PC, sizes), for when something looks off.
  const [info, setInfo] = useState(false);
  const [, tick] = useState(0);
  useEffect(() => {
    if (!info) return;
    const t = window.setInterval(() => tick((n) => n + 1), 1000);
    return () => window.clearInterval(t);
  }, [info]);
  const [traffic, setTraffic] = useState<Awaited<ReturnType<typeof desktopApi.rdpStats>> | null>(null);
  useEffect(() => {
    if (!info) return;
    const load = () => void desktopApi.rdpStats(conn.id).then(setTraffic, () => setTraffic(null));
    load();
    const t = window.setInterval(load, 1000);
    return () => window.clearInterval(t);
  }, [info, conn.id]);
  const infoLines = (): string[] => {
    const u = traffic?.updates ?? [];
    const ptr = [5, 6, 8, 9, 10, 11, 12].reduce((a, k) => a + (u[k] ?? 0), 0);
    const c = host.current?.querySelector("iron-remote-desktop")?.shadowRoot?.querySelector("canvas");
    const r = scroller.current?.getBoundingClientRect();
    return [
      `Stato: ${state.s === "connected" ? "collegato" : state.s}`,
      `Desktop chiesto al PC: ${sentSize.current ? `${sentSize.current.width}×${sentSize.current.height}` : "—"} · zoom ${zoom === "fit" ? `Adatta (${Math.round(z * 100)}%)` : `${Math.round(z * 100)}%`} · scheda ${r ? `${Math.round(r.width)}×${Math.round(r.height)}` : "—"}${c ? ` · immagine ${c.width}×${c.height}` : ""}`,
      `Forme del cursore ricevute dal PC: ${cursor?.shapes ?? 0}${cursor?.last ? ` · ultima: ${cursor.last}` : ""}`,
      `Cursore impostato dal visore: ${c ? (c.style.cursor ? c.style.cursor.replace(/data:[^)"]+/, "data:…").slice(0, 120) : "(nessuno)") : "canvas non trovato"}`,
      traffic
        ? `Dal PC attraverso il ponte: ${traffic.tpkt} pacchetti lenti, ${traffic.fastpath} veloci; aggiornamenti del puntatore ${ptr} (nascosto ${u[5] ?? 0}, normale ${u[6] ?? 0}, posizione ${u[8] ?? 0}, a colori ${u[9] ?? 0}, dalla cache ${u[10] ?? 0}, nuovo ${u[11] ?? 0}, grande ${u[12] ?? 0}); grafica ${u[1] ?? 0} bitmap, ${u[4] ?? 0} comandi di superficie${traffic.broken ? " · conteggio interrotto (pacchetto non riconosciuto)" : ""}`
        : "Dal PC attraverso il ponte: —",
      ...(diag.current.length ? ["Appunti e file:", ...diag.current.slice(-15)] : ["Appunti e file: niente ancora"]),
      ...(engineLog.length ? ["Avvisi del motore RDP:", ...engineLog.slice(-8)] : ["Avvisi del motore RDP: nessuno"]),
    ];
  };
  return (
    <div ref={outer} className="flex h-full flex-col bg-zinc-900">
      <div className="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-zinc-200 bg-white px-3 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-950">
        <span className="flex min-w-0 items-center gap-1.5 truncate text-zinc-500">
          <span className={`inline-block size-1.5 shrink-0 rounded-full ${connected ? "bg-emerald-500" : state.s === "connecting" ? "bg-zinc-400" : "bg-red-600"}`} />
          {state.s === "connecting" ? "collegamento…" : connected ? "collegato" : state.s === "closed" ? "sessione chiusa" : "non collegato"}
        </span>
        <div className="flex-1" />
        <button className={`btn px-2 py-0.5 text-xs ${viewOnly ? "border-amber-500 text-amber-700 dark:text-amber-400" : ""}`} onClick={() => setViewOnly(!viewOnly)} title={viewOnly ? "Solo visione: mouse e tastiera non arrivano al PC. Clic per comandarlo" : "Mouse e tastiera arrivano al PC. Clic per guardare soltanto"}>
          <Eye className="size-3.5" /> {viewOnly ? "Solo visione" : "Comandi attivi"}
        </button>
        <ZoomMenu
          zoom={zoom}
          onZoom={setZoom}
          extra={[
            { header: `Risoluzione del PC${desk ? `: ${desk.w}×${desk.h}` : ""}` },
            { label: `Adegua alla scheda (${tabSize().width}×${tabSize().height})`, disabled: !connected, hint: "le finestre del PC si riadattano", onClick: () => setResolution(tabSize()) },
            { label: `Schermo del Mac (${macScreen().width}×${macScreen().height})`, disabled: !connected, onClick: () => setResolution(macScreen()) },
          ]}
        />
        <button className="btn px-2 py-0.5 text-xs" disabled={!connected || viewOnly} onClick={() => ui.current?.ctrlAltDel()} title="Manda Ctrl+Alt+Canc al PC">
          Ctrl+Alt+Canc
        </button>
        <button className="btn px-2 py-0.5 text-xs" disabled={!connected || viewOnly} onClick={() => ui.current?.metaKey()} title="Manda il tasto Windows al PC (menu Start)">
          Win
        </button>
        <span className="mx-0.5 h-4 border-l border-zinc-300 dark:border-zinc-700" />
        <button className="btn px-2 py-0.5 text-xs" disabled={!connected || viewOnly || files.xfer?.dir === "up"} onClick={() => void files.pickAndSend()} title="Sceglie file da mettere sul Desktop del PC (Skipper apre il Desktop in Esplora file e incolla). Puoi anche trascinarli dal Finder sullo schermo">
          <Upload className="size-3.5" /> Invia file
        </button>
        {files.remote.some((f) => !f.isDirectory) && (
          <span className="flex items-center">
            <button className="btn rounded-r-none px-2 py-0.5 text-xs border-sky-500 text-sky-700 dark:text-sky-400" disabled={!!files.xfer} onClick={() => void files.receive()} title={`Salva qui i file copiati sul PC (${files.remote.filter((f) => !f.isDirectory).map((f) => f.name).slice(0, 5).join(", ")}${files.remote.length > 5 ? "…" : ""}) in ${files.dest || "Download"}`}>
              <Download className="size-3.5" /> File dal PC ({files.remote.filter((f) => !f.isDirectory).length})
            </button>
            <button className="btn rounded-l-none border-l-0 px-1.5 py-0.5 text-xs" disabled={!!files.xfer} onClick={() => void files.receiveTo()} title="Scegli dove salvarli (la cartella viene ricordata)">
              <FolderInput className="size-3.5" />
            </button>
          </span>
        )}
        {files.lastSaved && !files.xfer && (
          <button className="btn px-2 py-0.5 text-xs" onClick={files.reveal} title="Mostra nel Finder l'ultimo file ricevuto">
            <FolderSearch className="size-3.5" />
          </button>
        )}
        {files.xfer && (
          <span className="flex items-center gap-1 text-zinc-500" title={files.xfer.name}>
            <Loader2 className="size-3 animate-spin" />
            {files.xfer.placing && files.xfer.pct === 0 && files.xfer.done === 0 ? "metto i file sul Desktop del PC…" : files.xfer.dir === "up" && files.xfer.pct === 0 && files.xfer.done === 0 ? "pronti: incolla sul PC con Ctrl+V" : `${files.xfer.dir === "up" ? "invio" : "ricevo"} ${files.xfer.done + 1 > files.xfer.total ? files.xfer.total : files.xfer.done + 1}/${files.xfer.total} · ${files.xfer.pct}%`}
          </span>
        )}
        <span className="mx-0.5 h-4 border-l border-zinc-300 dark:border-zinc-700" />
        <FullscreenButton target={outer} />
        <button className="btn px-2 py-0.5 text-xs" onClick={() => setRound((n) => n + 1)} title="Ricollega il desktop remoto">
          <RefreshCw className="size-3.5" />
        </button>
        <button className="btn px-2 py-0.5 text-xs" disabled={busy} onClick={() => void run(() => desktopApi.openRdp(conn.id))} title="Apre lo stesso PC in Windows App (file .rdp con l'indirizzo e l'utente)">
          <ExternalLink className="size-3.5" /> Windows App
        </button>
        <button className="btn px-2 py-0.5 text-xs" onClick={() => void run(async () => notify((await desktopApi.copyPassword(conn.id)) ? "Password copiata: gli appunti si svuotano tra 30 secondi" : "Questa risorsa non ha una password salvata", "info", { key: "desktop-copy" }))} title="Copia la password, per Windows App">
          <KeyRound className="size-3.5" />
        </button>
        <button className={`btn px-1.5 py-0.5 text-xs ${info ? "border-sky-500 text-sky-700 dark:text-sky-400" : ""}`} onClick={() => setInfo(!info)} title="Informazioni sul collegamento (cursore, misure)">
          <Info className="size-3.5" />
        </button>
        <GuideButton />
      </div>
      {info && (
        <div className="flex shrink-0 items-start gap-2 border-b border-zinc-200 bg-zinc-50 px-3 py-1.5 text-[11px] text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400">
          <pre className="min-w-0 flex-1 whitespace-pre-wrap select-text">{infoLines().join("\n")}</pre>
          <button className="btn px-2 py-0.5 text-xs" onClick={() => void navigator.clipboard.writeText(infoLines().join("\n")).then(() => notify("Informazioni copiate", "info", { key: "desktop-copy" }))}>
            <ClipboardCopy className="size-3.5" /> Copia
          </button>
        </div>
      )}
      <div ref={layer} className="relative min-h-0 flex-1 overflow-hidden">
        <div ref={scroller} className={`absolute inset-0 overflow-auto bg-white dark:bg-black ${connected ? "" : "invisible"}`}>
          {/* Centred with auto margins: a screen bigger than the tab scrolls from its top-left corner
              (flex centring would push its left part out of reach). */}
          <div className="flex h-max min-h-full w-max min-w-full">
            <div ref={host} className="m-auto shrink-0" style={box ?? { width: "100%", height: "100%" }} />
          </div>
        </div>
        {viewOnly && connected && <div className="absolute inset-0 cursor-not-allowed" title="Solo visione" onMouseDown={(e) => e.preventDefault()} onWheel={(e) => scroller.current?.scrollBy(e.deltaX, e.deltaY)} />}
        {files.dropping && (
          <div className="pointer-events-none absolute inset-3 flex items-center justify-center rounded-lg border-2 border-dashed border-sky-400 bg-sky-500/15 text-sm font-medium text-white">
            {viewOnly ? "Rilascia per mandare i file al PC, poi incollali lì con Ctrl+V" : "Rilascia per mettere i file sul Desktop del PC"}
          </div>
        )}
        {!connected && (
          <div className="absolute inset-0 flex items-center justify-center p-6 text-center text-sm text-zinc-300">
            {state.s === "connecting" ? (
              <span className="flex items-center gap-2">
                <Loader2 className="size-4 animate-spin" /> Collegamento al desktop remoto…
              </span>
            ) : (
              <div className="max-w-2xl">
                <p className="select-text">{state.s === "error" ? state.msg : `La sessione è chiusa${state.s === "closed" && state.reason ? `: ${state.reason}` : "."}`}</p>
                <button className="btn mt-3" onClick={() => setRound((n) => n + 1)}>
                  <RefreshCw className="size-4" /> Ricollega
                </button>
                {state.s === "error" && state.details && state.details.length > 0 && (
                  <details open className="mt-3 text-left">
                    <summary className="cursor-pointer text-xs text-zinc-400">Dettagli del collegamento</summary>
                    <pre className="mt-2 max-h-72 overflow-auto rounded bg-black/40 p-2 text-[11px] leading-snug whitespace-pre-wrap select-text">{state.details.join("\n")}</pre>
                  </details>
                )}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
