/**
 * Clipboard and files on the Desktop of a Windows remote desktop, around IronRDP's web component.
 *
 * The component exposes only a few bound functions (`irgUserInteraction`), not its services: Skipper
 * gives it a wrapped engine module (`backend`) instead. Its SessionBuilder is a proxy that hands
 * over the session and the clipboard callbacks.
 *
 * The component's automatic clipboard reads `navigator.clipboard` every 100 ms, which WKWebView
 * refuses without a user gesture: it stays in manual mode and Skipper moves the data with the
 * Tauri clipboard plugin. Mac → PC when the screen takes the focus (or Ctrl is pressed on it) and
 * the Mac's clipboard changed (`desktop_clipboard_stamp`); PC → Mac as soon as the PC copies text
 * or an image. What happens is written in `log`, shown in the «ⓘ» panel.
 */
import { invoke } from "@tauri-apps/api/core";

/** Scancodes typed by `toDesktop`. */
const SC = { win: 0xe05b, ctrl: 0x1d, r: 0x13, v: 0x2f, w: 0x11, enter: 0x1c } as const;

type Backend = (typeof import("@devolutions/iron-remote-desktop-rdp"))["Backend"];
type ClipboardData = InstanceType<Backend["ClipboardData"]>;
type DeviceEvent = ReturnType<Backend["DeviceEvent"]["keyPressed"]>;
type Builder = InstanceType<Backend["SessionBuilder"]>;
type Session = Awaited<ReturnType<Builder["connect"]>>;

const clip = () => import("@tauri-apps/plugin-clipboard-manager");
const stamp = () => invoke<number | null>("desktop_clipboard_stamp").catch(() => null);

async function png(rgba: Uint8Array, width: number, height: number): Promise<Uint8Array | null> {
  const c = document.createElement("canvas");
  c.width = width;
  c.height = height;
  const ctx = c.getContext("2d");
  if (!ctx) return null;
  ctx.putImageData(new ImageData(new Uint8ClampedArray(rgba.buffer as ArrayBuffer, rgba.byteOffset, rgba.byteLength), width, height), 0, 0);
  const blob = await new Promise<Blob | null>((r) => c.toBlob(r, "image/png"));
  return blob ? new Uint8Array(await blob.arrayBuffer()) : null;
}

const sleep = (ms: number, signal: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const t = window.setTimeout(resolve, ms);
    signal.addEventListener("abort", () => (window.clearTimeout(t), reject(new DOMException("annullato", "AbortError"))), { once: true });
  });

/** Pauses of `toDesktop`: the Run window opening, then Explorer on the Desktop folder. */
export const DESKTOP_STEPS = { settle: 300, run: 800, explorer: 1800 };

const brief = (t: string) => `${t.length} caratteri («${t.slice(0, 30).replace(/\s+/g, " ")}${t.length > 30 ? "…" : ""}»)`;
const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Files of this Mac in the PC's clipboard (rdpFiles.ts). */
export interface MacFiles {
  /** Files copied in the Finder: put in the PC's clipboard, to paste where wanted. */
  fromMac(paths: string[]): Promise<void>;
  /** Something else replaced them in the PC's clipboard; true if files were waiting. */
  replaced(): boolean;
}

/**
 * One RDP session's bridge. `busy`: files wait in the PC's clipboard (a text sent now would
 * replace them). `log`: a line for the «ⓘ» panel.
 */
export function rdpBridge(raw: Backend, busy: () => boolean, log: (s: string) => void, files?: MacFiles) {
  let session: Session | null = null;
  let lastStamp: number | null = null;
  let lastKey = "";
  let lastSent: ClipboardData | null = null;
  let running: Promise<void> | null = null;
  /**
   * The RDP clipboard channel is ready: before, what is sent is lost («clipboard channel is not in
   * Ready state», files especially). The PC's first clipboard request says it; a few seconds at most.
   */
  let clipReady = false;
  /** A send asked before the channel was ready, done when it is. */
  let deferred: string | null = null;
  const channelReady = (how: string) => {
    if (clipReady) return false;
    clipReady = true;
    log(`appunti: canale pronto (${how})`);
    if (deferred) void queue(deferred);
    deferred = null;
    return true;
  };

  log(`webview: contesto sicuro ${window.isSecureContext ? "sì" : "no"}, API appunti ${navigator.clipboard ? ("read" in navigator.clipboard ? "completa" : "solo testo") : "assente"}`);

  const apply = (events: DeviceEvent[]) => {
    if (!session) return;
    const tx = new raw.InputTransaction();
    events.forEach((e) => tx.addEvent(e));
    session.applyInputs(tx);
  };

  /** PC → Mac, then the component's own callback if it registered one. */
  const onRemote = (orig?: (d: ClipboardData) => void) => (d: ClipboardData) => {
    void fromPc(d);
    orig?.(d);
  };
  /** The PC asks for the clipboard again (at the start of the session): the last one sent, else empty. */
  const onForce = (orig?: () => void) => () => {
    // At the start the answer (a format list, empty if nothing was sent) completes the channel's
    // setup: the Mac's clipboard waiting for it goes a moment later.
    if (!clipReady) setTimeout(() => channelReady("il PC ha chiesto gli appunti"), 500);
    if (lastSent && session) {
      log("il PC chiede di nuovo gli appunti: rimando gli ultimi");
      void session.onClipboardPaste(lastSent).catch((e: unknown) => log(`appunti: errore nel rimandarli: ${errText(e)}`));
    } else if (orig) orig();
    else if (session) void session.onClipboardPaste(new raw.ClipboardData()).catch(() => {});
  };

  /**
   * The builder of the component's session, seen through: session and clipboard callbacks come
   * here. The component registers its clipboard callbacks only if it can use the browser's
   * clipboard (secure context, full Clipboard API): when it gives up, the bridge registers them
   * itself, otherwise the RDP clipboard is never opened.
   */
  const wrap = (b: Builder): Builder => {
    let remoteSet = false;
    let forceSet = false;
    return new Proxy(b, {
      get(t, k) {
        const v = Reflect.get(t, k, t) as unknown;
        if (typeof v !== "function") return v;
        return (...args: unknown[]) => {
          if (k === "remoteClipboardChangedCallback") {
            args = [onRemote(args[0] as (d: ClipboardData) => void)];
            remoteSet = true;
          } else if (k === "forceClipboardUpdateCallback") {
            args = [onForce(args[0] as () => void)];
            forceSet = true;
          } else if (k === "connect") {
            if (!remoteSet) t.remoteClipboardChangedCallback(onRemote());
            if (!forceSet) t.forceClipboardUpdateCallback(onForce());
            log(remoteSet ? "appunti: aperti dal visore" : "appunti: il visore non li apriva, li apre Skipper");
          }
          const r = (v as (...a: unknown[]) => unknown).apply(t, args);
          if (k === "connect")
            return (r as Promise<Session>).then((s) => {
              session = s;
              log("sessione RDP agganciata: appunti e tastiera attivi");
              setTimeout(() => channelReady("dopo 5 secondi"), 5000);
              return s;
            });
          return r;
        };
      },
    });
  };
  function SessionBuilder() {
    return wrap(new raw.SessionBuilder());
  }

  /** The engine module to give the component (`el.module`). */
  const backend = { ...raw, SessionBuilder } as unknown as Backend;

  function queue(why: string): Promise<void> {
    running ??= sendToPc(why)
      .catch((e) => log(`appunti verso il PC: errore: ${errText(e)}`))
      .finally(() => (running = null));
    return running;
  }

  /** This Mac's clipboard to the PC, if it changed since the last time. */
  const sendToPc = async (why: string) => {
    if (!session) return log(`appunti verso il PC (${why}): sessione non ancora pronta`);
    if (!clipReady) {
      deferred = why;
      return log(`appunti verso il PC (${why}): aspetto che il canale degli appunti sia pronto`);
    }
    if (busy()) return log(`appunti verso il PC (${why}): saltati, ci sono file in attesa di essere incollati`);
    const s = await stamp();
    if (s !== null && s === lastStamp) return;
    // Files copied in the Finder (⌘C): to the PC's clipboard like dropped ones, pasted with Ctrl+V.
    const paths = files ? await invoke<string[]>("desktop_clipboard_files").catch(() => [] as string[]) : [];
    if (paths.length) {
      lastStamp = s;
      const key = `f:${paths.join("\n")}`;
      if (key === lastKey) return;
      lastKey = key;
      lastSent = null;
      log(`appunti verso il PC (${why}): ${paths.length === 1 ? `il file «${paths[0].split("/").pop()}»` : `${paths.length} file`} copiato nel Finder, incolla con Ctrl+V in una cartella`);
      void files!.fromMac(paths);
      return;
    }
    const c = await clip();
    const data = new raw.ClipboardData();
    const text = await c.readText().catch(() => "");
    let key = "";
    let what = "";
    if (text) {
      key = `t:${text}`;
      what = `testo, ${brief(text)}`;
      if (key === lastKey) return void (lastStamp = s);
      data.addText("text/plain", text);
    } else {
      const img = await c.readImage().catch(() => null);
      if (img) {
        const { width, height } = await img.size();
        const bytes = await png(await img.rgba(), width, height);
        img.close().catch(() => {});
        if (bytes) {
          key = `i:${s ?? `${width}x${height}:${bytes.length}`}`;
          what = `immagine ${width}×${height}, ${Math.round(bytes.length / 1024)} KB`;
          if (key === lastKey) return void (lastStamp = s);
          data.addBinary("image/png", bytes);
        }
      }
    }
    lastStamp = s;
    if (data.isEmpty()) return log(`appunti verso il PC (${why}): gli appunti del Mac non hanno testo né immagini`);
    if (busy()) return;
    lastKey = key;
    lastSent = data;
    if (files?.replaced()) log("i file copiati prima non sono più negli appunti del PC");
    await session.onClipboardPaste(data);
    log(`appunti verso il PC (${why}): ${what}`);
  };

  /** PC → Mac: what the PC just copied (text, else a PNG image); files are offered by rdpFiles. */
  const fromPc = async (d: ClipboardData) => {
    try {
      // The PC's clipboard changed: files from the Mac not pasted yet are gone from it.
      files?.replaced();
      const items = d.items().map((i) => ({ type: i.mimeType(), value: i.value() as unknown }));
      const text = items.find((i) => i.type === "text/plain" && typeof i.value === "string");
      const image = items.find((i) => i.type === "image/png" && i.value instanceof Uint8Array);
      const c = await clip();
      if (text) {
        await c.writeText(text.value as string);
        lastKey = `t:${text.value as string}`;
        log(`appunti dal PC: testo, ${brief(text.value as string)}`);
      } else if (image) {
        await c.writeImage(image.value as Uint8Array);
        lastKey = "";
        log(`appunti dal PC: immagine, ${Math.round((image.value as Uint8Array).length / 1024)} KB`);
      } else return log(`appunti dal PC: formati non gestiti (${items.map((i) => i.type).join(", ") || "nessuno"}); i file arrivano con «File dal PC»`);
      // Not sent back to the PC at the next focus.
      lastStamp = await stamp();
    } catch (e) {
      log(`appunti dal PC: errore: ${errText(e)}`);
    }
  };

  return {
    backend,
    /** A line in the «ⓘ» panel. */
    log,
    get connected() {
      return !!session;
    },
    /** Mac → PC (one at a time; a call during another is dropped). */
    toPc: queue,
    /** For a window `keydown` listener: Ctrl pressed on the screen sends the Mac's clipboard first (a paste may follow). */
    noteKey(e: KeyboardEvent) {
      if (e.type === "keydown" && !e.repeat && e.code.startsWith("Control")) void queue("Ctrl");
    },
    /** All keys and buttons up on the PC (focus gone elsewhere: the keyups will not come). */
    release() {
      session?.releaseAllInputs();
    },
    /**
     * Files waiting in the PC's clipboard pasted on its Desktop: Win+R, `shell:Desktop` (typed as
     * characters, whatever the PC's keyboard layout), Enter, then Ctrl+V in the Explorer window
     * that opens. Keys only: if Win+R is blocked or the PC is slow, the files stay in its clipboard.
     */
    async toDesktop(signal: AbortSignal) {
      const D = raw.DeviceEvent;
      const tx = (ev: DeviceEvent[]) => {
        if (signal.aborted) throw new DOMException("annullato", "AbortError");
        apply(ev);
      };
      if (!session) throw new Error("non collegato");
      await sleep(DESKTOP_STEPS.settle, signal);
      this.release();
      log("file: Win+R");
      tx([D.keyPressed(SC.win), D.keyPressed(SC.r), D.keyReleased(SC.r), D.keyReleased(SC.win)]);
      await sleep(DESKTOP_STEPS.run, signal);
      log("file: scrivo shell:Desktop e Invio");
      tx([...[..."shell:Desktop"].flatMap((ch) => [D.unicodePressed(ch), D.unicodeReleased(ch)]), D.keyPressed(SC.enter), D.keyReleased(SC.enter)]);
      await sleep(DESKTOP_STEPS.explorer, signal);
      log("file: Ctrl+V nel Desktop");
      tx([D.keyPressed(SC.ctrl), D.keyPressed(SC.v), D.keyReleased(SC.v), D.keyReleased(SC.ctrl)]);
    },
    /**
     * The files arrived: the Explorer window `toDesktop` opened is closed (Ctrl+W). Not if the PC
     * was used meanwhile (`touched`): the window in front may be another one.
     */
    closeDesktop(touched: boolean) {
      if (touched) return log("file: finestra del Desktop lasciata aperta (hai usato il PC nel frattempo)");
      log("file: arrivati, chiudo la finestra del Desktop (Ctrl+W)");
      apply([raw.DeviceEvent.keyPressed(SC.ctrl), raw.DeviceEvent.keyPressed(SC.w), raw.DeviceEvent.keyReleased(SC.w), raw.DeviceEvent.keyReleased(SC.ctrl)]);
    },
  };
}

export type RdpBridge = ReturnType<typeof rdpBridge>;
