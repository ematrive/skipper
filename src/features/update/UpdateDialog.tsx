/** «Skipper X.Y.Z disponibile»: the notes, then download, install and restart. */
import { openUrl } from "@tauri-apps/plugin-opener";
import { Loader2, RefreshCw } from "lucide-react";
import { useState } from "react";
import { toAppError } from "../../lib/api";
import { Modal } from "../../lib/Modal";
import { Markdown, type MdContext } from "../help/Markdown";
import { dismissUpdate, notesSince, skipVersion, updateApi, useUpdate, type ReleaseInfo } from "./update";

const mb = (n: number) => `${(n / 1024 / 1024).toFixed(1)} MB`;

const ctx: MdContext = {
  image: () => undefined,
  link: (href) => {
    if (/^https?:/.test(href)) void openUrl(href);
  },
};

export function UpdateDialog({ info, current, onClose }: { info: ReleaseInfo; current: string; onClose: () => void }) {
  const [got, setGot] = useState<{ bytes: number; total: number } | null>(null);
  const [installing, setInstalling] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const notes = notesSince(info, current);
  // Downloaded already in the background (Impostazioni → Aggiornamenti): installing is immediate.
  const upd = useUpdate();
  const ready = upd.ready === info.version;
  const busy = got !== null || installing;

  const update = async () => {
    setError(null);
    try {
      if (!ready) {
        setGot({ bytes: 0, total: 0 });
        await updateApi.download((bytes, total) => setGot({ bytes, total }));
        setGot(null);
      }
      setInstalling(true);
      // Skipper closes and starts again in the new version: nothing after this line runs.
      await updateApi.installAndRestart();
    } catch (e) {
      setError(toAppError(e).message);
      setGot(null);
      setInstalling(false);
    }
  };

  const later = () => {
    dismissUpdate();
    onClose();
  };

  return (
    <Modal
      title={`Skipper ${info.version} disponibile`}
      onClose={onClose}
      wide
      help="installazione#aggiornare"
      footer={
        <>
          <button className="btn mr-auto" onClick={() => (skipVersion(), onClose())} disabled={busy} title="Non annunciarla più: avvisa solo per la versione dopo. Si annulla in Impostazioni → Aggiornamenti">
            Salta questa versione
          </button>
          <button className="btn" onClick={later} disabled={busy}>
            Più tardi
          </button>
          <button className="btn btn-primary" onClick={update} disabled={busy}>
            {busy ? <Loader2 className="size-4 animate-spin" /> : <RefreshCw className="size-4" />} {installing ? "Installazione…" : ready ? "Installa e riavvia (già scaricata)" : "Aggiorna e riavvia"}
          </button>
        </>
      }
    >
      <p className="mb-3 text-sm text-zinc-600 dark:text-zinc-400">
        Hai la v{current}. La v{info.version} è pubblicata{info.date ? ` dal ${info.date.split("-").reverse().join("/")}` : ""}. Skipper la scarica, controlla la firma, si chiude e si riapre aggiornato: connessioni e password restano.
      </p>
      {error && <p className="mb-3 rounded bg-red-50 px-2 py-1 text-xs text-red-800 dark:bg-red-950 dark:text-red-300">{error}</p>}
      {got !== null && (
        <div className="mb-3">
          <div className="h-1.5 overflow-hidden rounded bg-zinc-200 dark:bg-zinc-800">
            <div className="h-full bg-sky-600 transition-all" style={{ width: `${got.total ? Math.min(100, (got.bytes / got.total) * 100) : 0}%` }} />
          </div>
          <div className="mt-1 text-xs text-zinc-500">{got.total ? `${mb(got.bytes)} di ${mb(got.total)}` : mb(got.bytes)}</div>
        </div>
      )}
      <div className="space-y-4 text-sm">
        {notes.map((n) => (
          <section key={n.version}>
            <h3 className="mb-1 font-semibold">
              Versione {n.version}
              {n.date && <span className="ml-2 font-normal text-zinc-400">{n.date.split("-").reverse().join("/")}</span>}
            </h3>
            <div className="text-[13px] select-text">
              <Markdown source={n.body} ctx={ctx} />
            </div>
          </section>
        ))}
      </div>
    </Modal>
  );
}
