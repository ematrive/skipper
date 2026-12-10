/**
 * Files to and from a Windows remote desktop through the RDP clipboard (IronRDP's
 * RdpFileTransferProvider): files sent from here wait in the PC's clipboard until they are pasted,
 * and `desktop` pastes them on its Desktop with the keyboard, closing the Explorer window it opened
 * once they arrived (rdpClipboard.ts: `toDesktop`, `closeDesktop`); if that
 * does not start the transfer they are pasted by hand (Ctrl+V in Explorer). Files copied on the PC
 * (Ctrl+C) are offered here and saved in a folder of this computer, Download by default. There is
 * no shared folder (\\tsclient) in the web client.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { elementAtDrop } from "../../lib/nativeDrop";
import { notify } from "../../lib/notify";
import { errText } from "./DesktopView";

type Provider = InstanceType<typeof import("@devolutions/iron-remote-desktop-rdp").RdpFileTransferProvider>;
type FileInfo = import("@devolutions/iron-remote-desktop-rdp").FileInfo;
type DroppedFile = import("@devolutions/iron-remote-desktop-rdp").DroppedFile;

export interface Transfer {
  dir: "up" | "down";
  name: string;
  pct: number;
  /** Files done and in the batch. */
  done: number;
  total: number;
  /** Being pasted on the PC's Desktop by Skipper. */
  placing?: boolean;
}

interface DropEntry {
  path: string;
  name: string;
  relDir: string;
  size: number;
  isDir: boolean;
  modifiedMs: number;
}

/** Above this the provider (which keeps the file in memory) is not asked: a clear message instead. */
const MAX_BYTES = 2 * 1024 ** 3;

const destKey = (connId: string) => `skipper:rdp-dest:${connId}`;
function savedDest(connId: string): string {
  try {
    return localStorage.getItem(destKey(connId)) ?? "";
  } catch {
    return "";
  }
}
function rememberDest(connId: string, dir: string) {
  try {
    localStorage.setItem(destKey(connId), dir);
  } catch {
    /* private window: not remembered */
  }
}

const enc = (s: string) => encodeURIComponent(s);

/** After placing the files, how long the PC has to start asking for them. */
const PASTE_WAIT_MS = 4000;
/** After the last file arrived, before closing the Desktop window (Explorer finishes writing). */
const CLOSE_WAIT_MS = 700;

/** Files put on the PC's Desktop: `place` pastes them there, `close` closes the window it opened. */
export interface DesktopPlacer {
  place(signal: AbortSignal): Promise<void>;
  close(touched: boolean): void;
}

/**
 * File transfer of one RDP screen: `attach` is given the provider before connecting; the rest is
 * what the bar shows and does. `host` is the screen, where files from the Finder are dropped.
 */
export function useRdpFiles(connId: string, host: React.RefObject<HTMLElement | null>, active: boolean, desktop?: DesktopPlacer) {
  const provider = useRef<Provider | null>(null);
  const placeRef = useRef(desktop);
  placeRef.current = desktop;
  /** The PC asked for the files being sent (a paste started). */
  const started = useRef(false);
  /**
   * Files are being placed on the Desktop, or travelling to the PC (set at once, the state shows up
   * at the next render): the Mac's clipboard is not sent meanwhile.
   */
  const sending = useRef(false);
  const isSending = useCallback(() => sending.current || (!!waiting.current && started.current), []);
  /** The batch waiting in the PC's clipboard, to drop when something replaces it. */
  const waiting = useRef<{ batch: number; drop: () => void } | null>(null);
  const batchSeq = useRef(0);
  const [remote, setRemote] = useState<FileInfo[]>([]);
  const [xfer, setXfer] = useState<Transfer | null>(null);
  const [dropping, setDropping] = useState(false);
  const [dest, setDest] = useState(() => savedDest(connId));
  const [lastSaved, setLastSaved] = useState<string | null>(null);

  const attach = useCallback((p: Provider) => {
    provider.current = p;
    setRemote([]);
    setXfer(null);
    p.on("files-available", (files) => setRemote(files));
    p.on("upload-progress", (x) => {
      started.current = true;
      setXfer((t) => ({ ...(t?.dir === "up" ? t : {}), dir: "up", name: x.fileName, pct: Math.round(x.percentage), done: t?.dir === "up" ? t.done : 0, total: t?.dir === "up" ? t.total : 1 }));
    });
    p.on("upload-complete", () => {
      started.current = true;
      setXfer((t) => (t && t.dir === "up" ? { ...t, done: t.done + 1, pct: 100 } : t));
    });
    p.on("download-progress", (x) => setXfer((t) => ({ dir: "down", name: x.fileName, pct: Math.round(x.percentage), done: t?.dir === "down" ? t.done : 0, total: t?.dir === "down" ? t.total : 1 })));
    p.on("error", (e) => notify(`File${e.fileName ? ` «${e.fileName}»` : ""}: ${e.message}`, "err"));
  }, []);

  const detach = useCallback(() => {
    provider.current = null;
    waiting.current?.drop();
    setRemote([]);
    setXfer(null);
  }, []);

  /**
   * Files ready in the PC's clipboard: they travel when pasted there. `toDesktop`: Skipper pastes
   * them on the Desktop (drag and drop, «Invia file»); false for files copied in the Finder, pasted
   * by hand where wanted.
   */
  const send = useCallback(async (files: File[] | DroppedFile[], toDesktop = true) => {
    const p = provider.current;
    if (!p || files.length === 0) return;
    const real = (files as (File | DroppedFile)[]).filter((f) => !("isDirectory" in f && f.isDirectory));
    const bytes = real.reduce((a, f) => a + f.size, 0);
    if (bytes > MAX_BYTES) return notify("Troppo grande per il desktop remoto (oltre 2 GB): dividilo o usa Windows App", "warn");
    const what = real.length === 1 ? `«${real[0].name}»` : `${real.length} file`;
    const byHand = `${real.length === 1 ? `${what} è pronto` : `${what} pronti`} sul PC: apri una cartella in Esplora file e incolla con Ctrl+V`;
    const placing = toDesktop ? placeRef.current : undefined;
    // A batch not pasted yet is replaced by this one (the PC's clipboard holds one at a time).
    waiting.current?.drop();
    const batch = ++batchSeq.current;
    let dropped = false;
    const gone = new Promise<void>((resolve) => {
      waiting.current = { batch, drop: () => ((dropped = true), resolve()) };
    });
    started.current = false;
    sending.current = !!placing;
    let onDesktop = false;
    setXfer({ dir: "up", name: real[0]?.name ?? "", pct: 0, done: 0, total: real.length, placing: !!placing });
    if (!placing) notify(byHand, "info", { key: "rdp-files" });
    try {
      const upload = p.uploadFiles(files).completion;
      upload.catch(() => {});
      if (placing) {
        // Typing or clicking on the screen meanwhile stops the keys sent to the PC, and leaves the
        // Desktop window open at the end (the one in front may be another).
        const stop = new AbortController();
        const abort = () => stop.abort();
        window.addEventListener("keydown", abort, true);
        window.addEventListener("pointerdown", abort, true);
        try {
          try {
            await placing.place(stop.signal);
            await Promise.race([upload, new Promise((r) => setTimeout(r, PASTE_WAIT_MS))]);
          } catch {
            /* stopped: pasted by hand */
          }
          setXfer((t) => (t && t.dir === "up" ? { ...t, placing: false } : t));
          onDesktop = started.current;
          if (!started.current && provider.current === p) notify(`Non sono riuscito a mettere ${what} sul Desktop del PC: apri una cartella in Esplora file e incolla con Ctrl+V`, "warn", { key: "rdp-files" });
          await Promise.race([upload, gone]);
          if (onDesktop && !dropped && provider.current === p) {
            await new Promise((r) => setTimeout(r, CLOSE_WAIT_MS));
            placing.close(stop.signal.aborted);
          }
        } finally {
          window.removeEventListener("keydown", abort, true);
          window.removeEventListener("pointerdown", abort, true);
        }
      }
      await Promise.race([upload, gone]);
      if (dropped) return;
      notify(`${real.length === 1 ? `${what} inviato` : `${what} inviati`} al PC${onDesktop ? ", sul Desktop" : ""}`, "ok", { key: "rdp-files" });
    } catch (e) {
      notify(`Invio dei file: ${errText(e)}`, "err", { key: "rdp-files" });
    } finally {
      if (batchSeq.current === batch) {
        sending.current = false;
        waiting.current = null;
        setXfer(null);
      }
    }
  }, []);

  /**
   * Something else went in the PC's clipboard (a new copy on the Mac): the files not pasted yet are
   * no longer there. Files already travelling (a paste started) are left to finish.
   */
  const replaced = useCallback(() => {
    if (started.current || !waiting.current) return false;
    waiting.current.drop();
    return true;
  }, []);

  const pickAndSend = useCallback(async () => {
    const p = provider.current;
    if (!p) return;
    const files = await p.showFilePicker({ multiple: true }).catch(() => [] as File[]);
    if (files.length) await send(files);
  }, [send]);

  /** Saves the files copied on the PC (folders keep their structure) in `to`, or the remembered folder. */
  const receive = useCallback(
    async (to?: string) => {
      const p = provider.current;
      if (!p || remote.length === 0) return;
      const folder = to ?? dest;
      const files = remote.map((f, i) => ({ f, i })).filter(({ f }) => !f.isDirectory);
      const big = files.find(({ f }) => f.size > MAX_BYTES);
      if (big) return notify(`«${big.f.name}» è oltre 2 GB: copialo con Windows App`, "warn");
      setXfer({ dir: "down", name: files[0]?.f.name ?? "", pct: 0, done: 0, total: files.length });
      let saved = "";
      try {
        for (const { f, i } of files) {
          const blob = await p.downloadFile(f, i).completion;
          const data = new Uint8Array(await blob.arrayBuffer());
          saved = await invoke<string>("desktop_save_file", data, { headers: { "x-name": enc(f.name), "x-dir": enc(f.path ?? ""), "x-dest": enc(folder) } });
          setXfer((t) => (t ? { ...t, done: t.done + 1 } : t));
        }
        setLastSaved(saved);
        notify(`${files.length === 1 ? `«${files[0].f.name}» salvato` : `${files.length} file salvati`} in ${folder ? folder.split("/").pop() : "Download"}`, "ok", { key: "rdp-files" });
      } catch (e) {
        notify(`Ricezione dei file: ${errText(e)}`, "err", { key: "rdp-files" });
      } finally {
        setXfer(null);
      }
    },
    [remote, dest],
  );

  const receiveTo = useCallback(async () => {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const dir = await open({ directory: true, title: "Dove salvare i file del PC" }).catch(() => null);
    if (typeof dir !== "string") return;
    setDest(dir);
    rememberDest(connId, dir);
    await receive(dir);
  }, [connId, receive]);

  const reveal = useCallback(() => {
    if (lastSaved) void import("@tauri-apps/plugin-opener").then((o) => o.revealItemInDir(lastSaved)).catch((e) => notify(errText(e), "err"));
  }, [lastSaved]);

  /** Files of this Mac by path (dropped, or copied in the Finder) read and put in the PC's clipboard. */
  const sendPaths = useCallback(
    async (paths: string[], toDesktop: boolean) => {
      if (!provider.current) return;
      try {
        const list = await invoke<DropEntry[]>("desktop_drop_list", { paths });
        const big = list.reduce((a, e) => a + (e.isDir ? 0 : e.size), 0);
        if (big > MAX_BYTES) return notify("Troppo grande per il desktop remoto (oltre 2 GB): dividilo o usa Windows App", "warn");
        const files: DroppedFile[] = [];
        for (const e of list) {
          const file = e.isDir ? null : new File([await invoke<ArrayBuffer>("desktop_read_file", { path: e.path })], e.name, { lastModified: e.modifiedMs });
          files.push({ file, name: e.name, size: e.size, lastModified: e.modifiedMs, path: e.relDir || undefined, isDirectory: e.isDir });
        }
        await send(files, toDesktop);
      } catch (err) {
        notify(`File ${toDesktop ? "trascinati" : "copiati"}: ${errText(err)}`, "err");
      }
    },
    [send],
  );

  // Files dragged from the Finder onto the screen: read here and put in the PC's clipboard.
  const sendRef = useRef(sendPaths);
  sendRef.current = sendPaths;
  useEffect(() => {
    if (!active) return;
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    const over = (x: number, y: number) => !!elementAtDrop(x, y, host.current);
    try {
      getCurrentWebview()
        .onDragDropEvent((ev) => {
          const p = ev.payload;
          if (p.type === "enter" || p.type === "over") setDropping(!!provider.current && over(p.position.x, p.position.y));
          else if (p.type === "leave") setDropping(false);
          else if (p.type === "drop") {
            setDropping(false);
            if (!provider.current || !over(p.position.x, p.position.y)) return;
            void sendRef.current(p.paths, true);
          }
        })
        .then((u) => (cancelled ? u() : (unlisten = u)))
        .catch(() => {});
    } catch {
      /* not running inside Tauri */
    }
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [active, host]);

  return { attach, detach, remote, xfer, dropping, dest, lastSaved, pickAndSend, sendPaths, receive, receiveTo, reveal, isSending, replaced };
}
