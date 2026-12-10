/**
 * «Blocca Skipper con Touch ID»: covers the window at start and after the Mac's screen locked,
 * until Touch ID (or the Mac's password). The state lives in the backend (src-tauri/src/lockwatch.rs):
 * reloading the page does not get around it. Only the window: the monitor and the agents go on.
 */
import { listen } from "@tauri-apps/api/event";
import { Fingerprint, Loader2, Lock } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { lockApi, toAppError, type LockState } from "../../lib/api";

/** Inside Tauri the window starts covered until the backend says whether it is locked (no flash
 *  of content); in the browser (screenshots, tests) the command does not exist: nothing to cover. */
const IN_TAURI = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

let current = false;
/** The backend has answered at least once: components mounted later start from `current`. */
let known = false;
const subs = new Set<(locked: boolean) => void>();
function publish(locked: boolean) {
  current = locked;
  known = true;
  subs.forEach((f) => f(locked));
}

/** Locked (or not known yet in Tauri): the app underneath is made `inert`. */
export function useLocked() {
  const [v, setV] = useState(known ? current : IN_TAURI);
  useEffect(() => {
    subs.add(setV);
    return () => void subs.delete(setV);
  }, []);
  return v;
}

export function LockScreen() {
  const [st, setSt] = useState<LockState | null | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Asked once by itself per lock (when the window has the focus); then with the button.
  const asked = useRef(false);

  useEffect(() => {
    lockApi.state().then((v) => setSt(v ?? null), () => setSt(null));
    const un = listen<LockState>("app:locked", (e) => {
      asked.current = false;
      setError(null);
      setSt(e.payload);
    });
    return () => void un.then((f) => f()).catch(() => {});
  }, []);

  const unlock = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      setSt(await lockApi.unlock());
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  }, []);

  const unknown = st === undefined && IN_TAURI;
  const locked = !!st?.locked || unknown;
  useEffect(() => publish(locked), [locked]);

  // Keyboard: global shortcuts (⌘K…) listen on window; while locked only the overlay gets keys.
  const overlay = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!locked) return;
    const stop = (e: KeyboardEvent) => {
      if (overlay.current?.contains(e.target as Node)) return;
      e.stopImmediatePropagation();
      e.preventDefault();
    };
    window.addEventListener("keydown", stop, true);
    window.addEventListener("keyup", stop, true);
    return () => {
      window.removeEventListener("keydown", stop, true);
      window.removeEventListener("keyup", stop, true);
    };
  }, [locked]);

  useEffect(() => {
    if (!st?.locked) return;
    const go = () => {
      if (!asked.current && document.hasFocus()) {
        asked.current = true;
        void unlock();
      }
    };
    go();
    window.addEventListener("focus", go);
    return () => window.removeEventListener("focus", go);
  }, [st?.locked, unlock]);

  if (!locked) return null;
  if (unknown) return <div className="fixed inset-0 z-[1000] bg-zinc-100 dark:bg-zinc-950" data-tauri-drag-region />;
  return (
    <div ref={overlay} className="fixed inset-0 z-[1000] flex flex-col items-center justify-center gap-4 bg-zinc-100 dark:bg-zinc-950" data-tauri-drag-region>
      <Lock className="size-10 text-zinc-400" />
      <h1 className="text-lg font-semibold">Skipper è bloccato</h1>
      <p className="max-w-sm text-center text-sm text-zinc-500">Il monitoraggio e gli agenti continuano a lavorare. Per tornare all'app serve Touch ID (o la password del Mac).</p>
      <button className="btn btn-primary px-4 py-2" onClick={() => void unlock()} disabled={busy} autoFocus>
        {busy ? <Loader2 className="size-4 animate-spin" /> : <Fingerprint className="size-4" />} Sblocca con Touch ID
      </button>
      {error && <p className="max-w-sm text-center text-xs text-red-600 select-text">{error}</p>}
    </div>
  );
}
