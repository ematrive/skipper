/**
 * The box under a tile of Host before an analysis starts: what it shows and what it runs on the
 * server (commands, duration, priority, sudo), Avvia / Annulla and «Non chiedere più» (per
 * analysis, in the settings; Impostazioni → Avvio e comportamento asks again).
 */
import { Play, ShieldAlert, Terminal } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { getSettings, setSetting } from "../../lib/settings";

export type AnalysisKind = "procs" | "disk" | "system" | "services";

export const ANALYSES: Record<AnalysisKind, { title: string; what: string; runs: string[] }> = {
  procs: {
    title: "CPU e memoria",
    what: "Chi usa la CPU e la memoria, raggruppato per servizio e container, con gli avvisi.",
    runs: [
      "Ogni 3 secondi legge /proc (CPU, memoria, processi) e ps, alla priorità più bassa (renice 19).",
      "Solo mentre il pannello è aperto e visibile: chiuso il pannello o cambiata scheda, il comando si ferma.",
      "Sola lettura, senza sudo.",
    ],
  },
  disk: {
    title: "Spazio su disco",
    what: "Le cartelle più grandi del disco, un livello alla volta, e cosa si può liberare.",
    runs: [
      "du sulla cartella scelta, solo sul suo filesystem, a bassa priorità (nice e ionice): può far lavorare il disco.",
      "Si ferma comunque dopo 2 minuti; scendendo nelle cartelle parte una nuova analisi.",
      "Sola lettura; con sudo legge anche le cartelle protette (/root, /var/lib/docker).",
    ],
  },
  system: {
    title: "Sistema",
    what: "Riavvii e come sono finiti, riavvio necessario, kernel, aggiornamenti in attesa, aggiornamenti automatici, orologio.",
    runs: [
      "Una lettura sola di pochi secondi: last, journalctl --list-boots, apt list --upgradable (dalla cache: non scarica niente), uname, timedatectl.",
      "Sola lettura, senza sudo.",
    ],
  },
  services: {
    title: "Diagnosi dei servizi",
    what: "Le unità in errore e i servizi che si riavviano di continuo: perché si sono fermati, le ultime righe del log, i processi uccisi per memoria esaurita.",
    runs: [
      "Una lettura sola di pochi secondi: systemctl list-units e show, le ultime 30 righe di journalctl per ogni unità (al massimo 12), i messaggi del kernel degli ultimi 7 giorni.",
      "Sola lettura, senza sudo. Le azioni (Riavvia, Azzera errore) le lanci tu e chiedono conferma.",
    ],
  },
};

/** Whether the box is skipped for `kind`. */
export const analysisSkipped = (kind: AnalysisKind) => !!getSettings().hostAnalysisSkip[kind];

export function AnalysisPrompt({ kind, anchor, production, extra, onStart, onCancel }: { kind: AnalysisKind; anchor: DOMRect; production?: boolean; extra?: ReactNode; onStart: () => void; onCancel: () => void }) {
  const a = ANALYSES[kind];
  const ref = useRef<HTMLDivElement>(null);
  const [skip, setSkip] = useState(false);
  const [pos, setPos] = useState<{ top: number; left: number }>({ top: anchor.bottom + 6, left: anchor.left });
  const W = 400;

  useLayoutEffect(() => {
    const h = ref.current?.offsetHeight ?? 260;
    const left = Math.max(8, Math.min(anchor.left, window.innerWidth - W - 8));
    const below = anchor.bottom + 6;
    const top = below + h > window.innerHeight - 8 ? Math.max(8, anchor.top - h - 6) : below;
    setPos({ top, left });
  }, [anchor]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onCancel();
    const down = (e: MouseEvent) => ref.current && !ref.current.contains(e.target as Node) && onCancel();
    window.addEventListener("keydown", key);
    // After the click that opened it.
    const t = setTimeout(() => window.addEventListener("mousedown", down), 0);
    return () => {
      clearTimeout(t);
      window.removeEventListener("keydown", key);
      window.removeEventListener("mousedown", down);
    };
  }, [onCancel]);

  const start = () => {
    if (skip) setSetting("hostAnalysisSkip", { ...getSettings().hostAnalysisSkip, [kind]: true });
    onStart();
  };

  return (
    <div
      ref={ref}
      role="dialog"
      aria-label={a.title}
      className="anim-fade fixed z-50 rounded-lg border border-zinc-200 bg-white p-3 text-xs shadow-xl dark:border-zinc-700 dark:bg-zinc-900"
      style={{ top: pos.top, left: pos.left, width: W }}
    >
      <div className="mb-1 text-sm font-semibold">{a.title}</div>
      <p className="mb-2 text-zinc-600 dark:text-zinc-400">{a.what}</p>
      <div className="mb-1 flex items-center gap-1 font-semibold">
        <Terminal className="size-3.5 text-zinc-500" /> Cosa esegue sul server
      </div>
      <ul className="mb-2 list-disc space-y-0.5 pl-5 text-zinc-600 dark:text-zinc-400">
        {a.runs.map((r) => (
          <li key={r}>{r}</li>
        ))}
      </ul>
      {production && (
        <p className="mb-2 flex items-center gap-1.5 rounded bg-red-50 px-2 py-1 text-red-800 dark:bg-red-950 dark:text-red-300">
          <ShieldAlert className="size-3.5 shrink-0" /> Server di produzione: l'analisi legge e basta, ma gira sulla macchina dei clienti.
        </p>
      )}
      {extra}
      <div className="mt-2 flex items-center gap-2">
        <label className="flex items-center gap-1 text-zinc-500" title="Si riattiva in Impostazioni → Avvio e comportamento">
          <input type="checkbox" checked={skip} onChange={(e) => setSkip(e.target.checked)} /> Non chiedere più
        </label>
        <div className="flex-1" />
        <button className="btn px-2 py-1 text-xs" onClick={onCancel}>
          Annulla
        </button>
        <button className="btn btn-primary px-2 py-1 text-xs" onClick={start} autoFocus>
          <Play className="size-3.5" /> Avvia
        </button>
      </div>
    </div>
  );
}
