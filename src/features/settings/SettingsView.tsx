/**
 * Impostazioni (⌘,): one column of boxes grouped in categories, with an index on the left
 * (width dragged and remembered; a row of buttons on top in a narrow window) that follows the
 * scrolling. Boxes of features missing on this Mac (Touch ID) are not shown, nor in the index.
 */
import { aiRedetect, useAiVersion } from "../../lib/ai";
import { tunnelApi, useActiveTunnels } from "../../lib/tunnels";
import { Activity, FolderGit2, Bell, Bot, Brain, Bug, FolderOpen, LayoutTemplate, Star, Trash2, X, DatabaseBackup, Download, ChevronDown, ChevronUp, Fingerprint, Flame, Gauge, KeyRound, Loader2, Mail, MessagesSquare, Network, Palette, Power, RotateCcw, Shield, Sparkles, SquareTerminal, Table2, type LucideIcon } from "lucide-react";
import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { usePaneSize } from "../../lib/colwidths";
import { AI_MEMORY_EVENT, AI_MEMORY_MAX, aiMemoryApi, type AiMemory, api, braveApi, googleApi, helpdeskApi, type HelpdeskSettings, type MailCleanSettings, lockApi, mcpExternalApi, mcpServersApi, toAppError, worklogApi, type WorklogSettings, type ServerConfig, type BraveSettings, type CalendarInfo, type CalendarSettings, type GoogleStatus, type LockState, type McpExternalStatus, type McpServer } from "../../lib/api";
import { McpImportDialog } from "../mcp/McpImportDialog";
import { mcpServersChanged } from "../../lib/mcpSaved";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { BACKUP_EXT, backupApi, describe, MIN_PASSPHRASE } from "../../lib/backup";
import { open, save } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { monitorApi, refreshMonitor, updateMonitorSettings, useMonitor, type GchatSettings, type LocalStatus, type NtfySettings } from "../../lib/monitor";
import { ACCENTS } from "../../lib/accents";
import { appZoom, setAppZoom, ZOOM_MAX, ZOOM_MIN } from "../../lib/gestures";
import { setAutoCountMB, useAutoCountMB } from "../../lib/prefs";
import { restoreEnabled, setRestoreEnabled } from "../../lib/session";
import { DEFAULTS, MONO_FONTS, monoStack, resetSettings, setSetting, useSettings, type Settings } from "../../lib/settings";
import { setTheme, useTheme, type Theme } from "../../lib/theme";
import { HelpButton } from "../help/HelpButton";
import { termTheme, TERM_THEMES } from "../terminal/themes";
import { clipboardWrite } from "../terminal/TerminalPane";
import { notify } from "../../lib/notify";
import { pwApi, type PwSettings } from "../../lib/passwords";
import { gotoSettingsCat, SETTINGS_GOTO_EVENT, takeSettingsCat } from "../../lib/settingsNav";
import { netwatchApi, type NetwatchState } from "../../lib/netwatch";
import { useTeam } from "../team/team";
import { getVersion } from "@tauri-apps/api/app";
import { autoCheck, checkUpdateNow, showUpdate, unskipVersion, useUpdate } from "../update/update";
import { panelApi } from "../../lib/menubarPanel";
import { MENUBAR_SAVED_EVENT, menubarApi, WIDGET_LABELS, type MenubarPalette, type MenubarState, type MenubarWidget } from "../../lib/menubar";
import { navigate, openTool } from "../../lib/nav";
import { ANALYSES, type AnalysisKind } from "../sinlog/AnalysisPrompt";
import { diagApi, type DiagState } from "../../lib/diaglog";
import { shortPath, useWebPages } from "../../lib/webpages";
import { captureLayout, currentLayout, moveTab, removeTab, subscribeCurrent, type StartupLayout } from "../../lib/startupLayout";
import { paneLabel, useTabNames, type LabelCtx } from "../../lib/rightTabs";
import { SPLIT_TOOLS } from "../../lib/toolPanes";

/** Categories of the index, in the order of the page. */
const CATS: { id: string; label: string; icon: LucideIcon }[] = [
  { id: "aspetto", label: "Aspetto", icon: Palette },
  { id: "editor", label: "Editor e tabelle", icon: Table2 },
  { id: "avvio", label: "Avvio e comportamento", icon: Power },
  { id: "multitasking", label: "Multitasking", icon: FolderGit2 },
  { id: "background", label: "Attività in background", icon: Activity },
  { id: "barra", label: "Barra dei menu", icon: Gauge },
  { id: "aggiornamenti", label: "Aggiornamenti", icon: Download },
  { id: "terminale", label: "Terminale", icon: SquareTerminal },
  { id: "notifiche", label: "Notifiche", icon: Bell },
  { id: "rete", label: "Rete", icon: Network },
  { id: "sicurezza", label: "Sicurezza", icon: Shield },
  { id: "assistente", label: "Assistente", icon: Sparkles },
  { id: "agenti", label: "Agenti", icon: Bot },
  { id: "google", label: "Google", icon: Mail },
  { id: "backup", label: "Backup e migrazione", icon: DatabaseBackup },
  { id: "diagnostica", label: "Diagnostica", icon: Bug },
];

/** The boxes of a category: hidden (and out of the index) when none of them is shown. */
function Cat({ id, children }: { id: string; children: ReactNode }) {
  return (
    <div data-cat={id} className="flex scroll-mt-4 flex-col gap-4 empty:hidden">
      {children}
    </div>
  );
}

/** A box: icon, title, help, and «Predefiniti» when one of `keys` differs from its default. */
function Section({ title, icon: Icon, iconClass = "text-zinc-500", keys = [], children, help, danger }: { title: string; icon: LucideIcon; iconClass?: string; keys?: (keyof Settings)[]; children: ReactNode; help: string; danger?: boolean }) {
  const s = useSettings();
  // JSON: object settings (hostAnalysisSkip) come back from localStorage as new objects.
  const changed = keys.some((k) => JSON.stringify(s[k]) !== JSON.stringify(DEFAULTS[k]));
  return (
    <section className={`rounded-lg border bg-white dark:bg-zinc-900 ${danger ? "border-red-300 dark:border-red-900" : "border-zinc-200 dark:border-zinc-800"}`}>
      <header className="flex items-center gap-2 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <Icon className={`size-4 shrink-0 ${iconClass}`} />
        <h2 className="font-semibold">{title}</h2>
        <HelpButton topic={help} />
        {changed && (
          <button className="ml-auto flex items-center gap-1 text-xs text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200" onClick={() => resetSettings(keys)} title="Riporta i valori predefiniti di questa sezione">
            <RotateCcw className="size-3.5" /> Predefiniti
          </button>
        )}
      </header>
      <div className="divide-y divide-zinc-100 dark:divide-zinc-800">{children}</div>
    </section>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 px-4 py-2">
      <div className="min-w-48 flex-1">
        <div>{label}</div>
        {hint && <div className="text-xs text-zinc-500 [overflow-wrap:anywhere]">{hint}</div>}
      </div>
      <div className="flex flex-wrap items-center justify-end gap-2">{children}</div>
    </div>
  );
}

function Seg<T extends string>({ value, options, onChange }: { value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return (
    <div className="flex overflow-hidden rounded-md border border-zinc-300 text-xs dark:border-zinc-700" role="radiogroup">
      {options.map(([v, l]) => (
        <button key={v} role="radio" aria-checked={value === v} className={`px-2 py-1 ${value === v ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`} onClick={() => onChange(v)}>
          {l}
        </button>
      ))}
    </div>
  );
}

const Toggle = ({ k }: { k: keyof Settings }) => {
  const s = useSettings();
  return <input type="checkbox" className="size-4" checked={!!s[k]} onChange={(e) => setSetting(k, e.target.checked as never)} />;
};

const Num = ({ k, min, max, step = 1, unit }: { k: keyof Settings; min: number; max: number; step?: number; unit?: string }) => {
  const s = useSettings();
  return (
    <label className="flex items-center gap-1 text-xs">
      <input
        type="number"
        className="field w-24 py-1 text-right"
        min={min}
        max={max}
        step={step}
        value={s[k] as number}
        onChange={(e) => {
          const v = Number(e.target.value);
          if (Number.isFinite(v)) setSetting(k, Math.min(max, Math.max(min, v)) as never);
        }}
      />
      {unit}
    </label>
  );
};

export function SettingsView() {
  const s = useSettings();
  const { theme, resolved } = useTheme();
  const [zoom, setZoom] = useState(appZoom());
  const [restore, setRestore] = useState(restoreEnabled());
  const [mb] = useAutoCountMB();
  const preview = termTheme(s.termTheme, resolved === "dark");

  // Index: the categories with something shown (boxes load late or are missing), and the one
  // at the top of the scrolled page.
  const nav = usePaneSize("settings:nav", { def: 220, min: 160, max: 360 });
  const scroller = useRef<HTMLDivElement>(null);
  const [cats, setCats] = useState<string[]>([]);
  const [current, setCurrent] = useState("aspetto");
  useEffect(() => {
    const root = scroller.current;
    if (!root) return;
    const read = () => setCats([...root.querySelectorAll<HTMLElement>("[data-cat]")].filter((el) => el.childElementCount > 0).map((el) => el.dataset.cat!));
    read();
    const mo = new MutationObserver(read);
    mo.observe(root, { childList: true, subtree: true });
    return () => mo.disconnect();
  }, []);
  const onScroll = () => {
    const root = scroller.current;
    if (!root) return;
    const top = root.getBoundingClientRect().top + 24;
    // At the bottom the last categories may never reach the top: the last one wins.
    const end = root.scrollTop + root.clientHeight >= root.scrollHeight - 4;
    let at = "";
    for (const el of root.querySelectorAll<HTMLElement>("[data-cat]")) if (el.childElementCount && (end || el.getBoundingClientRect().top <= top)) at = el.dataset.cat!;
    setCurrent(at || "aspetto");
  };
  const go = (id: string) => scroller.current?.querySelector(`[data-cat="${id}"]`)?.scrollIntoView({ block: "start", behavior: "smooth" });
  // «Impostazioni della barra dei menu…»: once the boxes loaded (some are read from the backend).
  useEffect(() => {
    const take = () => {
      const id = takeSettingsCat();
      if (id) setTimeout(() => (setCurrent(id), go(id)), 250);
    };
    take();
    window.addEventListener(SETTINGS_GOTO_EVENT, take);
    return () => window.removeEventListener(SETTINGS_GOTO_EVENT, take);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div className="flex h-full flex-col">
      <header className="flex items-center gap-3 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <h1 className="font-semibold">Impostazioni</h1>
        <span className="text-xs text-zinc-500">Valgono su questo Mac e si applicano subito.</span>
        <HelpButton className="ml-auto" topic="impostazioni" />
      </header>
      <div className="flex min-h-0 flex-1 flex-col md:flex-row">
        <nav
          aria-label="Categorie delle impostazioni"
          className="relative flex shrink-0 gap-1 overflow-x-auto border-b border-zinc-200 bg-zinc-50 p-2 md:w-(--nav-w) md:flex-col md:overflow-x-visible md:overflow-y-auto md:border-r md:border-b-0 dark:border-zinc-800 dark:bg-zinc-900/60"
          style={{ "--nav-w": `${nav.size}px` } as React.CSSProperties}
        >
          {CATS.filter((c) => cats.includes(c.id)).map((c) => (
            <button
              key={c.id}
              className={`flex shrink-0 items-center gap-2 rounded-md px-2.5 py-1.5 text-left ${current === c.id ? "bg-white font-medium shadow-sm dark:bg-zinc-800" : "text-zinc-600 hover:bg-zinc-200 dark:text-zinc-400 dark:hover:bg-zinc-800"}`}
              onClick={() => (setCurrent(c.id), go(c.id))}
            >
              <c.icon className="size-4 shrink-0" />
              <span className="truncate">{c.label}</span>
            </button>
          ))}
          <div className="hidden md:contents">{nav.handle}</div>
        </nav>
        <div ref={scroller} className="min-h-0 flex-1 overflow-auto" onScroll={onScroll}>
          <div className="mx-auto flex max-w-3xl flex-col gap-4 p-4 pb-[40vh]">
            <Cat id="aspetto">
              <Section title="Aspetto" icon={Palette} keys={["density", "accent", "uiFont"]} help="impostazioni#aspetto">
                <Row label="Tema">
                  <Seg<Theme>
                    value={theme}
                    options={[
                      ["light", "Chiaro"],
                      ["dark", "Scuro"],
                      ["system", "Come il Mac"],
                    ]}
                    onChange={setTheme}
                  />
                </Row>
                <Row label="Zoom" hint="Anche con il pizzico sul trackpad e ⌘+ / ⌘− dalla palette">
                  {/* Steps, not a slider: the zoom rescales the page under the pointer while dragging. */}
                  {(() => {
                    const set = (z: number) => {
                      setAppZoom(z);
                      setZoom(appZoom());
                    };
                    const steps = [0.8, 0.9, 1, 1.1, 1.25, 1.4];
                    return (
                      <>
                        <button className="btn px-2 py-0.5" disabled={zoom <= ZOOM_MIN + 0.001} onClick={() => set(Math.round((zoom - 0.05) * 100) / 100)} title="Riduci del 5%">
                          −
                        </button>
                        <span className="w-10 text-center text-xs tabular-nums">{Math.round(zoom * 100)}%</span>
                        <button className="btn px-2 py-0.5" disabled={zoom >= ZOOM_MAX - 0.001} onClick={() => set(Math.round((zoom + 0.05) * 100) / 100)} title="Aumenta del 5%">
                          +
                        </button>
                        <Seg value={String(zoom)} options={steps.map((z) => [String(z), `${Math.round(z * 100)}%`] as [string, string])} onChange={(v) => set(Number(v))} />
                      </>
                    );
                  })()}
                </Row>
                <Row label="Densità" hint="Spazi fra righe, pulsanti e pannelli">
                  <Seg
                    value={s.density}
                    options={[
                      ["compact", "Compatta"],
                      ["normal", "Normale"],
                      ["comfortable", "Comoda"],
                    ]}
                    onChange={(v) => setSetting("density", v)}
                  />
                </Row>
                <Row label="Colore di accento" hint="Selezione, pulsanti principali, collegamenti">
                  <div className="flex flex-wrap gap-1.5">
                    {Object.entries(ACCENTS).map(([k, a]) => (
                      <button
                        key={k}
                        title={a.label}
                        aria-label={a.label}
                        className={`size-6 rounded-full ${s.accent === k ? "ring-2 ring-zinc-900 ring-offset-2 dark:ring-white dark:ring-offset-zinc-900" : ""}`}
                        style={{ background: a.shades["600"] }}
                        onClick={() => setSetting("accent", k)}
                      />
                    ))}
                  </div>
                </Row>
                <Row label="Carattere dell'interfaccia">
                  <select className="field w-auto py-1" value={s.uiFont} onChange={(e) => setSetting("uiFont", e.target.value as Settings["uiFont"])}>
                    <option value="system">Sistema (SF Pro)</option>
                    <option value="rounded">Arrotondato (SF Pro Rounded)</option>
                    <option value="serif">Con grazie (New York)</option>
                    <option value="mono">Monospazio</option>
                  </select>
                </Row>
              </Section>
            </Cat>

            <Cat id="editor">
              <Section title="Editor e tabelle" icon={Table2} keys={["editorFont", "editorFontSize", "editorWrap"]} help="impostazioni#editor-e-tabelle">
                <Row label="Carattere degli editor" hint="Editor SQL, editor dei file, valori lunghi">
                  <select className="field w-auto py-1" value={s.editorFont} onChange={(e) => setSetting("editorFont", e.target.value)}>
                    {MONO_FONTS.map(([v, l]) => (
                      <option key={v} value={v}>
                        {l}
                      </option>
                    ))}
                  </select>
                  <Num k="editorFontSize" min={9} max={24} unit="pt" />
                </Row>
                <Row label="A capo automatico nell'editor SQL" hint="Le righe lunghe vanno a capo invece di scorrere in orizzontale">
                  <Toggle k="editorWrap" />
                </Row>
                <Row label="Conteggio automatico delle righe" hint="Le tabelle fino a questa dimensione mostrano il numero esatto di righe; 0 = mai">
                  <label className="flex items-center gap-1 text-xs">
                    <input type="number" className="field w-24 py-1 text-right" min={0} max={100000} value={mb} onChange={(e) => setAutoCountMB(Number(e.target.value) || 0)} /> MB
                  </label>
                </Row>
              </Section>
            </Cat>

            <Cat id="avvio">
              <Section title="Avvio e comportamento" icon={Power} keys={["startup", "whatsNewTour", "plainInputs", "hostAnalysisSkip", "gitTrusted"]} help="impostazioni#avvio-e-comportamento">
                <Row label="All'avvio mostra" hint="La pagina a sinistra e le schede a destra (Affianca)">
                  <Seg
                    value={s.startup}
                    options={[
                      ["last", "Come alla chiusura"],
                      ["home", "Home"],
                      ["layout", "Disposizione scelta"],
                    ]}
                    onChange={(v) => setSetting("startup", v)}
                  />
                </Row>
                {s.startup === "layout" && <StartupLayoutBox layout={s.startupLayout} />}
                <Row label="Riapri la sessione precedente" hint="Connessioni, query e terminali aperti alla chiusura">
                  <input
                    type="checkbox"
                    className="size-4"
                    checked={restore}
                    onChange={(e) => {
                      setRestoreEnabled(e.target.checked);
                      setRestore(e.target.checked);
                    }}
                  />
                </Row>
                <Row label="Mostra il tutorial delle novità dopo un aggiornamento" hint="Si rivede quando vuoi da Guida → Tutorial delle novità">
                  <Toggle k="whatsNewTour" />
                </Row>
                <Row label="Spiega le analisi di Host prima di avviarle" hint="Il riquadro con cosa eseguono sul server, prima di partire. Tolta la spunta (o con «Non chiedere più» nel riquadro), quell'analisi parte subito">
                  <div className="flex flex-wrap justify-end gap-x-3 gap-y-1 text-xs">
                    {(Object.keys(ANALYSES) as AnalysisKind[]).map((k) => (
                      <label key={k} className="flex items-center gap-1">
                        <input
                          type="checkbox"
                          className="size-3.5"
                          checked={!s.hostAnalysisSkip[k]}
                          onChange={(e) => {
                            const { [k]: _was, ...rest } = s.hostAnalysisSkip;
                            setSetting("hostAnalysisSkip", e.target.checked ? rest : { ...rest, [k]: true });
                          }}
                        />
                        {ANALYSES[k].title}
                      </label>
                    ))}
                  </div>
                </Row>
                <Row label="Repository git di altri utenti consentiti" hint="Letti dal pannello Git anche se appartengono a un altro utente del server (la loro configurazione può eseguire comandi)">
                  {Object.values(s.gitTrusted).some(Boolean) ? (
                    <button className="btn px-2 py-0.5 text-xs" onClick={() => setSetting("gitTrusted", {})} title={Object.keys(s.gitTrusted).filter((k) => s.gitTrusted[k]).map((k) => k.split("|").slice(1).join("|")).join("\n")}>
                      Revoca ({Object.values(s.gitTrusted).filter(Boolean).length})
                    </button>
                  ) : (
                    <span className="text-xs text-zinc-500">nessuno</span>
                  )}
                </Row>
                <Row label="Niente maiuscole e correzioni automatiche" hint="Nei campi di testo: «sinlog» resta «sinlog». Disattivato vale l'impostazione di macOS">
                  <Toggle k="plainInputs" />
                </Row>
              </Section>
            </Cat>

            <Cat id="multitasking">
              <ClientsSection />
            </Cat>

            <Cat id="background">
              <BackgroundSection />
            </Cat>

            <Cat id="barra">
              <MenubarSection />
            </Cat>

            <Cat id="aggiornamenti">
              <UpdatesSection />
            </Cat>

            <Cat id="terminale">
              <Section title="Terminale" icon={SquareTerminal} keys={["termFont", "termFontSize", "termTheme", "termCursor", "termCursorBlink", "termScrollback", "termScrollSpeed", "termCopyOnSelect", "termWebgl", "termOptionMeta", "termTmux", "termTmuxMouse", "termAutoReconnect", "termNotify"]} help="impostazioni#terminale">
                <Row label="Carattere" hint="Deve essere installato sul Mac; altrimenti si usa SF Mono">
                  <select className="field w-auto py-1" value={s.termFont} onChange={(e) => setSetting("termFont", e.target.value)}>
                    {MONO_FONTS.map(([v, l]) => (
                      <option key={v} value={v}>
                        {l}
                      </option>
                    ))}
                  </select>
                  <Num k="termFontSize" min={8} max={28} unit="pt" />
                </Row>
                <Row label="Colori">
                  <select className="field w-auto py-1" value={s.termTheme} onChange={(e) => setSetting("termTheme", e.target.value)}>
                    <option value="auto">Automatico (segue il tema)</option>
                    {Object.entries(TERM_THEMES).map(([k, t]) => (
                      <option key={k} value={k}>
                        {t.label}
                      </option>
                    ))}
                  </select>
                </Row>
                <div className="px-4 py-2">
                  <div className="rounded-md p-3 font-mono text-xs leading-5" style={{ background: preview.background, color: preview.foreground, fontFamily: monoStack(s.termFont), fontSize: s.termFontSize }}>
                    <div>
                      <span style={{ color: preview.green }}>utente@acme</span>:<span style={{ color: preview.blue }}>/srv/sinlog</span>$ systemctl status sinlog
                    </div>
                    <div>
                      <span style={{ color: preview.green }}>●</span> sinlog.service - SinLog <span style={{ color: preview.green }}>active (running)</span>
                    </div>
                    <div>
                      <span style={{ color: preview.red }}>ERROR</span> <span style={{ color: preview.yellow }}>WARN</span> <span style={{ color: preview.magenta }}>magenta</span> <span style={{ color: preview.cyan }}>cyan</span>{" "}
                      <span style={{ color: preview.brightBlack }}>commento</span>
                    </div>
                  </div>
                </div>
                <Row label="Cursore">
                  <Seg
                    value={s.termCursor}
                    options={[
                      ["block", "Blocco"],
                      ["bar", "Barra"],
                      ["underline", "Sottolineato"],
                    ]}
                    onChange={(v) => setSetting("termCursor", v)}
                  />
                  <label className="flex items-center gap-1 text-xs">
                    <Toggle k="termCursorBlink" /> lampeggia
                  </label>
                </Row>
                <Row label="Righe di cronologia" hint="Quante righe si possono rileggere scorrendo in su">
                  <Num k="termScrollback" min={1000} max={100000} step={1000} />
                </Row>
                <Row label="Velocità della rotellina" hint="Quanto scorre il terminale con la rotellina o il trackpad, anche in tmux, Claude Code, less e vim. Nella shell normale, con Option scorre 5 volte più veloce (in tmux e Claude Code Option serve a selezionare il testo)">
                  <Seg
                    value={String(s.termScrollSpeed)}
                    options={[
                      ["1", "Normale"],
                      ["1.5", "1,5×"],
                      ["2", "2×"],
                      ["3", "3×"],
                    ]}
                    onChange={(v) => setSetting("termScrollSpeed", Number(v))}
                  />
                </Row>
                <Row label="Copia alla selezione" hint="Il testo selezionato col mouse va subito negli appunti">
                  <Toggle k="termCopyOnSelect" />
                </Row>
                <Row label="Accelerazione GPU" hint="Disegna i terminali con la scheda grafica (WebGL), più fluido con molto output. Se un terminale diventa nero o mostra caratteri a caso e «Ridisegna» non basta, spegnila: vale subito per i terminali aperti">
                  <Toggle k="termWebgl" />
                </Row>
                <Row label="Option come Meta" hint="Option+lettera fa da Alt (tmux, emacs, Claude Code); con numeri e simboli Option scrive il carattere (~ è Option+5). Disattivato, Option scrive sempre i caratteri speciali">
                  <Toggle k="termOptionMeta" />
                </Row>
                <Row label="tmux di partenza" hint="I nuovi terminali si aprono in una sessione tmux che sopravvive alla chiusura (si cambia per ogni server dal pulsante tmux del Terminale)">
                  <Toggle k="termTmux" />
                </Row>
                <Row label="Rotellina in tmux" hint="Solo per i terminali in tmux: la rotellina scorre l'output passato (mouse on della sessione) invece di richiamare i comandi precedenti. Per selezionare il testo tieni premuto Option. Vale dalla prossima apertura o riconnessione del terminale">
                  <Toggle k="termTmuxMouse" />
                </Row>
                <Row label="Riconnessione automatica" hint="Se la connessione cade il terminale si riconnette da solo (con tmux ritrovi la sessione com'era)">
                  <Toggle k="termAutoReconnect" />
                </Row>
                <Row label="Notifiche dal terminale" hint="Quando un programma suona il campanello e il terminale non è in primo piano, quando Claude Code si ferma e quando un lavoro di almeno 30 secondi finisce, con Skipper in secondo piano">
                  <Toggle k="termNotify" />
                </Row>
              </Section>
            </Cat>

            <Cat id="notifiche">
              <NtfySection />
              <GchatSection />
            </Cat>
            <Cat id="rete">
              <NetbirdSection />
            </Cat>
            <Cat id="sicurezza">
              <LockSection />
              <PasswordsSection />
            </Cat>
            <Cat id="assistente">
              <AiSection />
              <MemorySection />
              <McpServersSection />
              <WorklogSection />
            </Cat>
            <Cat id="agenti">
              <ClaudeAccessSection />
              <BraveSection />
            </Cat>
            <Cat id="google">
              <GoogleSection />
            </Cat>
            <Cat id="backup">
              <BackupSection />
            </Cat>
            <Cat id="diagnostica">
              <DiagSection />
            </Cat>
          </div>
        </div>
      </div>
    </div>
  );
}

/** «Backup e migrazione»: everything in one encrypted file, to move Skipper to another Mac. */
function BackupSection() {
  const [busy, setBusy] = useState<"export" | "restore" | null>(null);
  const [last, setLast] = useState<string | null>(null);

  const doExport = async () => {
    const f = await formDialog({
      title: "Esporta un backup",
      body: `Il file contiene anche tutte le password, cifrate con questa passphrase (almeno ${MIN_PASSPHRASE} caratteri). Senza la passphrase il backup non si apre: tienila da parte.`,
      fields: [
        { name: "p1", label: "Passphrase", secret: true },
        { name: "p2", label: "Ripeti la passphrase", secret: true },
      ],
      confirmLabel: "Scegli dove salvarlo…",
    });
    if (!f) return;
    if (f.p1.length < MIN_PASSPHRASE) return notify(`La passphrase deve avere almeno ${MIN_PASSPHRASE} caratteri`, "err");
    if (f.p1 !== f.p2) return notify("Le due passphrase non coincidono", "err");
    const path = await save({ defaultPath: `Skipper-backup-${new Date().toISOString().slice(0, 10)}.${BACKUP_EXT}`, filters: [{ name: "Backup di Skipper", extensions: [BACKUP_EXT] }] });
    if (!path) return;
    setBusy("export");
    try {
      const sum = await backupApi.export(path, f.p1);
      setLast(`Esportato: ${describe(sum)}.`);
      notify("Backup esportato", "ok");
      if (sum.warnings.length) notify(`Sul nuovo Mac servirà anche: ${sum.warnings.join(" ")}`, "warn", { sticky: true });
    } catch (e) {
      notify(toAppError(e).message, "err");
    } finally {
      setBusy(null);
    }
  };

  const doRestore = async () => {
    const picked = await open({ multiple: false, directory: false, filters: [{ name: "Backup di Skipper", extensions: [BACKUP_EXT] }] });
    const path = typeof picked === "string" ? picked : null;
    if (!path) return;
    const f = await formDialog({ title: "Ripristina un backup", fields: [{ name: "p", label: "Passphrase del backup", secret: true }], confirmLabel: "Apri" });
    if (!f) return;
    setBusy("restore");
    try {
      const sum = await backupApi.inspect(path, f.p);
      const when = sum.created ? new Date(sum.created).toLocaleString("it-IT", { dateStyle: "long", timeStyle: "short" }) : "?";
      const body = [
        `Backup del ${when} (Skipper ${sum.version}): ${describe(sum)}.`,
        "",
        "Server, risorse, password e impostazioni di questo Mac vengono SOSTITUITI da quelli del backup, poi Skipper si riavvia. Quelli attuali restano solo come copia di sicurezza nella cartella dei dati.",
        ...(sum.warnings.length ? ["", "Da sistemare su questo Mac:", ...sum.warnings.map((w) => `• ${w}`)] : []),
        "",
        "Dopo il ripristino: nelle pagine web si accede di nuovo, il blocco della rete (se lo usi) va riapplicato, e alla prima connessione a ogni server Skipper chiede di confermarne l'impronta SSH.",
      ].join("\n");
      if (!(await confirmDialog({ title: "Sostituire tutti i dati di questo Mac?", body, confirmLabel: "Sostituisci e riavvia", danger: true }))) return;
      await backupApi.restore(path, f.p);
      await backupApi.relaunch();
    } catch (e) {
      notify(toAppError(e).message, "err");
    } finally {
      setBusy(null);
    }
  };

  return (
    <Section title="Backup e migrazione" icon={DatabaseBackup} help="impostazioni#backup-e-migrazione">
      <Row label="Esporta un backup" hint="Server, risorse, pagine web, Password, query salvate, API, bozze delle procedure, impostazioni e preferenze dell'interfaccia, con tutte le password, in un file cifrato con una passphrase. Senza storico (query, chiamate API, esecuzioni). Ti chiede Touch ID.">
        <button className="btn" disabled={!!busy} onClick={() => void doExport()}>
          {busy === "export" ? <Loader2 className="size-4 animate-spin" /> : <Download className="size-4" />} Esporta…
        </button>
      </Row>
      <Row label="Ripristina da un backup" hint="Per passare a un nuovo Mac: sostituisce tutti i dati di Skipper con quelli del backup, poi lo riavvia. Prima di sostituire mostra cosa contiene e cosa manca su questo Mac (per esempio i file delle chiavi SSH).">
        <button className="btn" disabled={!!busy} onClick={() => void doRestore()}>
          {busy === "restore" ? <Loader2 className="size-4 animate-spin" /> : <RotateCcw className="size-4" />} Ripristina…
        </button>
      </Row>
      {last && <div className="px-4 py-2 text-xs text-zinc-500">{last}</div>}
    </Section>
  );
}

/** «Disposizione scelta» at startup: the left page and the right tabs, taken from the screen, then trimmed and reordered. */
function StartupLayoutBox({ layout }: { layout: StartupLayout | null }) {
  const [ctx, setCtx] = useState<LabelCtx | null>(null);
  const { pages } = useWebPages();
  const cur = useSyncExternalStore(subscribeCurrent, currentLayout);
  useEffect(() => {
    Promise.all([api.listServers(), api.listConnections()]).then(([servers, conns]) => setCtx({ servers, resources: conns, webPages: pages, sections: {} }), () => {});
  }, [pages]);
  const save = (l: StartupLayout) => setSetting("startupLayout", l);
  const capture = () => {
    if (!cur) return;
    save(captureLayout(cur.left, cur.right, cur.cur, cur.sections));
    notify("Disposizione di avvio aggiornata");
  };
  const names = useTabNames();
  const label = (pane: string, sections: Record<string, string>) => names[pane] ?? (ctx ? paneLabel(pane, { ...ctx, sections }) : pane);
  const leftLabel = (loc: string) => {
    const [kind, id, sec] = loc.split("\t");
    if (kind === "ws") return label(id, { [id]: sec });
    if (kind === "web") return pages.find((p) => p.id === id)?.name ?? "Pagina web";
    if (id === "home") return "Home";
    if (id === "local") return "Questo Mac";
    return SPLIT_TOOLS.find((t) => t.id === id)?.label ?? id;
  };
  return (
    <div className="px-4 py-2">
      <div className="rounded-md border border-zinc-200 p-3 text-sm dark:border-zinc-800">
        {layout ? (
          <>
            <div className="flex items-center gap-2">
              <span className="w-20 shrink-0 text-xs text-zinc-500">A sinistra</span>
              <span className="truncate font-medium">{leftLabel(layout.left)}</span>
            </div>
            <div className="mt-2 flex items-start gap-2">
              <span className="w-20 shrink-0 pt-1 text-xs text-zinc-500">A destra</span>
              {layout.right.length ? (
                <ol className="min-w-0 flex-1">
                  {layout.right.map((t, i) => (
                    <li key={t} className="flex items-center gap-1 rounded px-1 py-0.5 hover:bg-zinc-100 dark:hover:bg-zinc-800">
                      <button className={`p-0.5 ${i === layout.cur ? "text-amber-500" : "text-zinc-400 hover:text-zinc-600"}`} title={i === layout.cur ? "In primo piano all'avvio" : "Metti in primo piano all'avvio"} onClick={() => save({ ...layout, cur: i })}>
                        <Star className={`size-3.5 ${i === layout.cur ? "fill-current" : ""}`} />
                      </button>
                      <span className="min-w-0 flex-1 truncate">{label(t, layout.sections)}</span>
                      <button className="p-0.5 text-zinc-500 hover:text-zinc-800 disabled:opacity-30 dark:hover:text-zinc-200" disabled={i === 0} title="Sposta prima" onClick={() => save(moveTab(layout, i, -1))}>
                        <ChevronUp className="size-3.5" />
                      </button>
                      <button className="p-0.5 text-zinc-500 hover:text-zinc-800 disabled:opacity-30 dark:hover:text-zinc-200" disabled={i === layout.right.length - 1} title="Sposta dopo" onClick={() => save(moveTab(layout, i, 1))}>
                        <ChevronDown className="size-3.5" />
                      </button>
                      <button className="p-0.5 text-zinc-500 hover:text-red-600" title="Togli dall'avvio" onClick={() => save(removeTab(layout, i))}>
                        <X className="size-3.5" />
                      </button>
                    </li>
                  ))}
                </ol>
              ) : (
                <span className="pt-1 text-zinc-500">nessuna scheda</span>
              )}
            </div>
            {layout.right.length > 0 && (layout.left === "tool\thome" || layout.left === "tool\tsettings") && <p className="mt-2 text-xs text-zinc-500">Con la Home a sinistra le schede di destra compaiono quando apri un server, uno strumento o una pagina web.</p>}
          </>
        ) : (
          <p className="text-zinc-500">Disponi le pagine come le vuoi (a sinistra e nelle schede di Affianca), poi premi <b>Usa la disposizione attuale</b>.</p>
        )}
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <button className="btn" disabled={!cur} onClick={capture} title="La pagina a sinistra prima delle Impostazioni e le schede a destra di adesso">
            <LayoutTemplate className="size-4" /> Usa la disposizione attuale
          </button>
          <span className="text-xs text-zinc-500">anche da ⌘K; le risorse mostrate si connettono all'avvio</span>
        </div>
      </div>
    </div>
  );
}

/** «Diagnostica»: logs of all of Skipper in a file, off by default, to send when something doesn't work. */
function DiagSection() {
  const [st, setSt] = useState<DiagState | null>(null);
  useEffect(() => {
    diagApi.get().then(setSt, () => {});
  }, []);
  const run = async (f: () => Promise<DiagState>, done?: string) => {
    try {
      setSt(await f());
      if (done) notify(done);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  const reveal = (path: string) => void import("@tauri-apps/plugin-opener").then((o) => o.revealItemInDir(path)).catch((e) => notify(toAppError(e).message, "err"));
  const doExport = async () => {
    try {
      const path = await diagApi.export();
      notify(`Log esportato in ${shortPath(path)}`);
      reveal(path);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  if (!st) return null;
  const kb = st.size < 1024 * 1024 ? `${Math.ceil(st.size / 1024)} KB` : `${(st.size / 1024 / 1024).toFixed(1)} MB`;
  return (
    <Section title="Diagnostica" icon={Bug} help="impostazioni#diagnostica">
      <Row label="Registra i log di diagnostica" hint="Spenti di default. Accesi, Skipper scrive in un file quello che fa (pagine web, download, connessioni, errori) per capire un problema. Senza password né token, ma con nomi di host, indirizzi e testo degli errori: dai un'occhiata prima di mandarli.">
        <input type="checkbox" className="size-4" checked={st.on} onChange={(e) => void run(() => diagApi.set(e.target.checked), e.target.checked ? "Log di diagnostica accesi: ripeti l'operazione che non va, poi esportali" : "Log di diagnostica spenti")} />
      </Row>
      <Row label="File dei log" hint={`${shortPath(st.path)} · ${st.size ? kb : "vuoto"} (al massimo circa 10 MB)`}>
        <button className="btn" disabled={!st.size} onClick={() => void doExport()} title="Copia i log in un file nella cartella Download, da mandare a chi ti aiuta">
          <Download className="size-4" /> Esporta per l'assistenza
        </button>
        <button className="btn" disabled={!st.size} onClick={() => reveal(st.path)}>
          <FolderOpen className="size-4" /> Mostra nel Finder
        </button>
        <button className="btn" disabled={!st.size} onClick={() => void run(diagApi.clear, "Log svuotati")}>
          <Trash2 className="size-4" /> Svuota
        </button>
      </Row>
    </Section>
  );
}

const lines = (v: string[]) => v.join("\n");
const unlines = (v: string) => v.split("\n").map((x) => x.trim()).filter(Boolean);

/** «Blocca Skipper con Touch ID» (macOS only). */
function LockSection() {
  const [st, setSt] = useState<LockState | null>(null);
  useEffect(() => {
    lockApi.state().then(setSt, () => {});
  }, []);
  if (!st?.available) return null;
  const set = async (on: boolean) => {
    try {
      setSt(await lockApi.set(on));
      notify(on ? "Touch ID attivo dal prossimo blocco dello schermo" : "Blocco con Touch ID disattivato");
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  return (
    <Section title="Touch ID" icon={Fingerprint} iconClass="text-sky-600" help="sicurezza#touch-id">
      <Row label="Blocca Skipper con Touch ID" hint="All'avvio e quando lo schermo del Mac si blocca; il monitoraggio e gli agenti continuano. Per disattivarlo serve Touch ID.">
        <input type="checkbox" className="size-4" checked={st.enabled} onChange={(e) => void set(e.target.checked)} />
      </Row>
    </Section>
  );
}

/** «Barra dei menu» (macOS): the widgets next to Skipper's icon, kept by the backend that draws them. */
/**
 * «Attività in background»: what keeps running while Skipper is open, in one place, each with
 * how often it runs and what it costs. The same settings as where they live (Dashboard,
 * Questo Mac → Connessioni, Barra dei menu, Google): read and written here too, not copies.
 */
function BackgroundSection() {
  const s = useSettings();
  const mon = useMonitor();
  const team = useTeam();
  const tunnels = useActiveTunnels();
  const [mb, setMb] = useState<MenubarState | null>(null);
  const [nw, setNw] = useState<NetwatchState | null>(null);
  const [cal, setCal] = useState<CalendarSettings | null>(null);
  useEffect(() => {
    void menubarApi.get().then(setMb, () => {});
    void netwatchApi.settings().then(setNw, () => {});
    void googleApi.calendarSettings().then(setCal, () => {});
    const saved = (e: Event) => setMb((e as CustomEvent<MenubarState>).detail);
    window.addEventListener(MENUBAR_SAVED_EVENT, saved);
    return () => window.removeEventListener(MENUBAR_SAVED_EVENT, saved);
  }, []);
  const fail = (e: unknown) => notify(toAppError(e).message, "err");
  const saveMb = (patch: Partial<MenubarState["settings"]>) => mb && void menubarApi.set({ ...mb.settings, ...patch }).then(setMb, fail);
  const mac = !!mb?.available || import.meta.env.DEV;
  const widgetsOn = mb?.settings.widgets.filter((w) => w.enabled) ?? [];
  /** The page of the feature: a category of these Impostazioni, or a place of the app. */
  const link = (label: string, to: string | (() => void)) => (
    <button className="text-xs text-sky-700 hover:underline dark:text-sky-400" onClick={() => (typeof to === "string" ? gotoSettingsCat(to) : to())}>
      {label}
    </button>
  );
  const claude = mb?.settings.widgets.find((w) => w.kind === "claude");
  return (
    <Section title="Attività in background" icon={Activity} keys={["teamSyncMin"]} help="impostazioni#attivita-in-background">
      <div className="px-4 py-2 text-xs text-zinc-500">
        Quello che Skipper fa da solo mentre è aperto, anche con la finestra chiusa. Ogni voce dice quanto spesso gira e cosa costa; spegnila se non ti serve. Le stesse scelte sono anche nella pagina della funzione. Con lo schermo bloccato le attività di questo Mac si fermano.
      </div>
      {mon && (
        <Row label="Monitoraggio dei server" hint="Si collega in SSH ai server e ai database monitorati e controlla disco, servizi, certificati; avvisi su ntfy e Google Chat. Le risorse da controllare si scelgono nella Dashboard">
          {link("Dashboard…", () => openTool("dashboard"))}
          <select className="field w-auto py-1" value={mon.settings.intervalMin} onChange={(e) => void updateMonitorSettings({ intervalMin: Number(e.target.value) }).catch(fail)}>
            <option value={0}>spento</option>
            <option value={5}>ogni 5 minuti</option>
            <option value={15}>ogni 15 minuti</option>
            <option value={30}>ogni 30 minuti</option>
          </select>
        </Row>
      )}
      {team.status?.joined && (
        <Row label="Sincronizzazione del team" hint="Si collega in SSH all'archivio del team per server e procedure. «A mano»: solo all'avvio, salvando un server e con «Sincronizza ora» nella barra laterale">
          <Seg<string>
            value={String(s.teamSyncMin)}
            options={[
              ["2", "2 min"],
              ["10", "10 min"],
              ["30", "30 min"],
              ["0", "A mano"],
            ]}
            onChange={(v) => setSetting("teamSyncMin", Number(v) as Settings["teamSyncMin"])}
          />
        </Row>
      )}
      <Row label="Ricerca aggiornamenti" hint="All'avvio e ogni ora legge nell'archivio del team (SSH) se c'è una versione nuova di Skipper">
        {link("Aggiornamenti…", "aggiornamenti")}
        <input type="checkbox" className="size-4" checked={s.updateAuto} onChange={(e) => setSetting("updateAuto", e.target.checked)} />
      </Row>
      {mac && mb && (
        <Row label="Widget della barra dei menu" hint={widgetsOn.length ? `${widgetsOn.length} ${widgetsOn.length === 1 ? "widget acceso" : "widget accesi"}, aggiornati ogni ${mb.settings.intervalS} s: letture di sistema senza processi (la batteria lancia pmset ogni 30 s)` : "Tutti spenti: nessuna lettura"}>
          {link("Barra dei menu…", "barra")}
          {widgetsOn.length > 0 && (
            <button className="btn px-2 py-1 text-xs" onClick={() => saveMb({ widgets: mb.settings.widgets.map((w) => ({ ...w, enabled: false })) })}>
              Spegni tutti
            </button>
          )}
        </Row>
      )}
      {mac && mb && claude && (
        <Row label="Widget Claude" hint="Acceso, lancia claude -p /usage ogni 5 minuti (Claude Code del Mac) e legge status.claude.com, per i limiti dell'abbonamento nella barra dei menu">
          {link("Barra dei menu…", "barra")}
          <input type="checkbox" className="size-4" checked={claude.enabled} onChange={(e) => saveMb({ widgets: mb.settings.widgets.map((w) => (w.kind === "claude" ? { ...w, enabled: e.target.checked } : w)) })} />
        </Row>
      )}
      {mac && mb && (
        <Row label="Qualità della rete" hint="Un ping ogni 10 secondi al router e a 1.1.1.1 (Cloudflare), per i quadratini verdi, gialli e rossi del pannello Rete e per il widget Rete colorato quando la rete è lenta">
          {link("Barra dei menu…", "barra")}
          <input type="checkbox" className="size-4" checked={mb.settings.netQuality} onChange={(e) => saveMb({ netQuality: e.target.checked })} />
        </Row>
      )}
      {mac && mb && (
        <Row label="IP pubblico nel pannello Rete" hint="Chiesto ad api.ipify.org al massimo ogni 5 minuti, solo con il pannello Rete aperto; la richiesta non contiene altro">
          {link("Barra dei menu…", "barra")}
          <input type="checkbox" className="size-4" checked={mb.settings.publicIp} onChange={(e) => saveMb({ publicIp: e.target.checked })} />
        </Row>
      )}
      {mac && nw?.available !== false && nw && (
        <Row label="Avvisi delle connessioni" hint="Lancia nettop ogni 10 secondi per notificare le app che si collegano a host nuovi o aprono porte (Questo Mac → Connessioni)">
          {link("Connessioni…", () => navigate({ type: "connections", connId: "local" }))}
          <input
            type="checkbox"
            className="size-4"
            checked={nw.settings.alerts}
            onChange={(e) =>
              void netwatchApi
                .setSettings({ ...nw.settings, alerts: e.target.checked })
                .then(setNw, fail)
            }
          />
        </Row>
      )}
      {tunnels.length > 0 && (
        <Row label="Tunnel accesi" hint={`${tunnels.map((t) => `${t.serverName} / ${t.label} (porta ${t.localPort})`).join(", ")}: ascoltano su questo computer e passano per la connessione SSH al server; senza connessioni non consumano niente`}>
          <button className="btn px-2 py-1 text-xs" onClick={() => void tunnelApi.stopAll().catch(fail)}>
            Spegni tutti
          </button>
        </Row>
      )}
      {cal && (
        <Row label="Calendario delle manutenzioni" hint={cal.maintenanceCal ? "Legge il calendario Google delle manutenzioni ogni 5 minuti. Per spegnerlo togli il calendario in Google" : "Spento: nessun calendario delle manutenzioni scelto"}>
          {link("Google…", "google")}
        </Row>
      )}
    </Section>
  );
}

/** «Aggiornamenti»: the version, the last search and its result, searching now, by themselves. */
function UpdatesSection() {
  const s = useSettings();
  const upd = useUpdate();
  const [version, setVersion] = useState("");
  useEffect(() => {
    void getVersion().then(setVersion, () => {});
  }, []);
  const latest = upd.check?.latest;
  const newer = upd.check?.available && latest ? latest.version : null;
  const when = (t: number) => `${new Date(t).toDateString() === new Date().toDateString() ? "oggi" : new Date(t).toLocaleDateString("it")} alle ${new Date(t).toLocaleTimeString("it", { hour: "2-digit", minute: "2-digit" })}`;
  const searchNow = () =>
    void checkUpdateNow().then((msg) => {
      if (msg) notify(msg, "info");
    });
  let result: ReactNode = <span className="text-zinc-500">non ancora cercati</span>;
  if (upd.error) result = <span className="text-red-600 dark:text-red-400">{upd.error}</span>;
  else if (newer)
    result = (
      <>
        <span className="font-medium">v{newer} disponibile</span>
        {upd.ready === latest!.version ? <span className="text-zinc-500"> · scaricata, pronta da installare</span> : upd.downloading ? <span className="text-zinc-500"> · in download…</span> : null}
        {s.updateSkipped === newer && <span className="text-zinc-500"> · saltata</span>}
      </>
    );
  else if (upd.check) result = <span className="text-emerald-700 dark:text-emerald-400">Skipper è aggiornato</span>;
  return (
    <Section title="Aggiornamenti" icon={Download} keys={["updateAuto", "updateDownload"]} help="impostazioni#aggiornamenti">
      <Row label={`Skipper ${version || upd.check?.current || ""}`} hint={upd.lastChecked ? `Ultima ricerca ${when(upd.lastChecked)}` : "Le nuove versioni arrivano dalle release del progetto su GitHub, firmate"}>
        <span className="text-xs">{result}</span>
        {newer && (
          <button className="btn btn-primary px-2 py-1 text-xs" onClick={() => showUpdate(true)}>
            Installa…
          </button>
        )}
        <button className="btn px-2 py-1 text-xs" onClick={searchNow} disabled={upd.checking}>
          {upd.checking && <Loader2 className="size-3.5 animate-spin" />} Cerca ora
        </button>
      </Row>
      <Row label="Cerca aggiornamenti da solo" hint="All'avvio e poi ogni ora. Con una versione nuova compare un avviso nella barra laterale e, con la finestra chiusa o dietro, una notifica">
        <Toggle k="updateAuto" />
      </Row>
      <Row label="Scarica da solo le nuove versioni" hint="In background, senza installarle: poi l'aggiornamento è immediato">
        <input type="checkbox" className="size-4" disabled={!s.updateAuto} checked={s.updateAuto && s.updateDownload} onChange={(e) => (setSetting("updateDownload", e.target.checked), e.target.checked && void autoCheck(0))} />
      </Row>
      {s.updateSkipped && (
        <Row label={`Versione saltata: v${s.updateSkipped}`} hint="Non viene annunciata; le versioni successive sì">
          <button className="btn px-2 py-1 text-xs" onClick={unskipVersion}>
            Annulla
          </button>
        </Row>
      )}
    </Section>
  );
}

function MenubarSection() {
  const [st, setSt] = useState<MenubarState | null>(null);
  const mon = useMonitor();
  useEffect(() => {
    void menubarApi.get().then(setSt, () => {});
    // Problems and positions follow the widgets, redrawn by the backend at each sample.
    const t = setInterval(() => void menubarApi.get().then((n) => setSt((cur) => (cur ? { ...cur, problems: n.problems, placed: n.placed } : n)), () => {}), 3000);
    // Saved from Attività in background (same page): its settings, so a save here does not undo them.
    const saved = (e: Event) => setSt((e as CustomEvent<MenubarState>).detail);
    window.addEventListener(MENUBAR_SAVED_EVENT, saved);
    return () => {
      clearInterval(t);
      window.removeEventListener(MENUBAR_SAVED_EVENT, saved);
    };
  }, []);
  // In development the section shows also without a menu bar (Linux), to try the panels.
  if (!st || (!st.available && !import.meta.env.DEV)) return null;
  const save = async (patch: Partial<MenubarState["settings"]>) => {
    const next = { ...st.settings, ...patch };
    setSt({ ...st, settings: next });
    try {
      setSt(await menubarApi.set(next));
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  const ws = st.settings.widgets;
  const setW = (i: number, patch: Partial<MenubarWidget>) => void save({ widgets: ws.map((w, j) => (j === i ? { ...w, ...patch } : w)) });
  const move = (i: number, d: -1 | 1) => {
    const next = [...ws];
    [next[i], next[i + d]] = [next[i + d], next[i]];
    void save({ widgets: next });
  };
  return (
    <Section title="Barra dei menu" icon={Gauge} help="impostazioni#barra-dei-menu">
      {mon && (
        <Row label="Resta nella barra dei menu" hint="Chiudendo la finestra Skipper continua: monitoraggio, widget e agenti restano attivi (⌘Q per uscire)">
          <input type="checkbox" className="size-4" checked={mon.settings.keepInTray} onChange={(e) => void updateMonitorSettings({ keepInTray: e.target.checked })} />
        </Row>
      )}
      <div className="px-4 py-2 text-xs text-zinc-500">
        Widget accanto all'icona di Skipper, da sinistra a destra in quest'ordine. Cliccandoli si apre un pannello con i grafici dell'ultima ora e i dettagli; «Prova» lo apre da qui. Se ne manca qualcuno, può darsi che la barra sia piena: macOS nasconde le voci che non ci stanno (anche dietro la tacca della fotocamera); prova a spegnerne qualcuno o sposta le voci tenendo premuto ⌘.
      </div>
      {st.problems.map((p) => (
        <div key={p} className="mx-4 mt-2 rounded border border-amber-300 bg-amber-50 px-2 py-1 text-xs text-amber-800 dark:border-amber-700 dark:bg-amber-950 dark:text-amber-200">
          {p}
        </div>
      ))}
      {ws.map((w, i) => {
        const l = WIDGET_LABELS[w.kind];
        return (
          <div key={w.kind} className="flex flex-wrap items-center gap-x-3 gap-y-1 px-4 py-2">
            <div className="flex flex-col">
              <button className="text-zinc-400 hover:text-zinc-800 disabled:opacity-30 dark:hover:text-zinc-200" disabled={i === 0} onClick={() => move(i, -1)} title="Più a sinistra">
                <ChevronUp className="size-3.5" />
              </button>
              <button className="text-zinc-400 hover:text-zinc-800 disabled:opacity-30 dark:hover:text-zinc-200" disabled={i === ws.length - 1} onClick={() => move(i, 1)} title="Più a destra">
                <ChevronDown className="size-3.5" />
              </button>
            </div>
            <label className="flex min-w-48 flex-1 items-start gap-2">
              <input type="checkbox" className="mt-0.5 size-4" checked={w.enabled} onChange={(e) => setW(i, { enabled: e.target.checked })} />
              <span>
                <span>{l.label}</span>
                <span className="block text-xs text-zinc-500">{l.hint}</span>
              </span>
            </label>
            <div className={`flex items-center gap-2 ${w.enabled ? "" : "pointer-events-none opacity-40"}`}>
              <div className="flex overflow-hidden rounded-md border border-zinc-300 text-xs dark:border-zinc-700" role="group" aria-label="Cosa mostrare">
                {(
                  [
                    ["graph", "Grafico", w.kind === "claude" ? "Due barre: sopra la sessione di 5 ore, sotto la settimana" : "Il piccolo grafico o l'icona"],
                    ["name", "Nome", w.kind === "net" ? "Le frecce ▲▼ davanti ai numeri" : "Il nome in piccolo sopra il numero"],
                    ["value", "Valore", "Il numero"],
                  ] as const
                ).map(([key, label, title]) => {
                  const on = w[key];
                  // The last part on stays: a widget shows at least one.
                  const last = on && [w.graph, w.name, w.value].filter(Boolean).length === 1;
                  return (
                    <button
                      key={key}
                      className={`px-2 py-1 ${on ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"} disabled:cursor-not-allowed`}
                      aria-pressed={on}
                      disabled={last}
                      title={last ? "Almeno una parte resta visibile" : title}
                      onClick={() => setW(i, { [key]: !on })}
                    >
                      {label}
                    </button>
                  );
                })}
              </div>
              {l.threshold && (
                <label className="flex items-center gap-1 text-xs" title={w.kind === "claude" ? "Quando la sessione o la settimana supera questa soglia il widget diventa rosso e arriva una notifica (una per periodo); vuoto: mai" : "Sopra questa soglia (sotto, per la batteria non collegata) il widget diventa rosso; vuoto: mai"}>
                  {l.threshold}
                  <input
                    type="number"
                    className="field w-16 py-1 text-right"
                    min={1}
                    max={100}
                    value={w.threshold ?? ""}
                    onChange={(e) => {
                      const v = e.target.value === "" ? null : Math.min(100, Math.max(1, Math.round(Number(e.target.value))));
                      if (v === null || Number.isFinite(v)) setW(i, { threshold: v });
                    }}
                  />
                  %
                </label>
              )}
            </div>
            <button className="btn px-2 py-1 text-xs" onClick={() => void panelApi.preview(w.kind).catch((e) => notify(toAppError(e).message, "err"))} title="Apre il pannello di questo widget, come cliccandolo nella barra dei menu">
              Prova
            </button>
          </div>
        );
      })}
      <Row label="Colori" hint="Grafici colorati secondo il carico (rete in blu e rosso), più chiari sulla barra scura e più intensi su quella chiara, con il testo nero o bianco. Se il testo non si legge, scegli tu se la barra è chiara o scura. Bianco e nero: come le icone di sistema, rossi solo oltre la soglia.">
        <Seg<MenubarPalette>
          value={st.settings.palette}
          options={[
            ["auto", "Automatici"],
            ["light", "Barra chiara"],
            ["dark", "Barra scura"],
            ["off", "Bianco e nero"],
          ]}
          onChange={(palette) => void save({ palette })}
        />
      </Row>
      {st.placed.length > 0 && <div className="px-4 pt-1 text-[11px] text-zinc-400" title="Come le riporta macOS: un widget con una posizione strana o fuori dallo schermo è nascosto">Posizione nella barra: {st.placed.join(" · ")}</div>}
      <Row label="Aggiorna ogni" hint="Con lo schermo bloccato i widget si fermano">
        <Seg
          value={String(st.settings.intervalS)}
          options={[
            ["1", "1 s"],
            ["2", "2 s"],
            ["5", "5 s"],
          ]}
          onChange={(v) => void save({ intervalS: Number(v) })}
        />
      </Row>
    </Section>
  );
}

/** «Password»: kept by the backend (it decides what to offer and how long they stay open). */
function PasswordsSection() {
  const [p, setP] = useState<PwSettings | null>(null);
  useEffect(() => {
    void pwApi.settings().then(setP, () => {});
  }, []);
  if (!p) return null;
  const save = async (next: PwSettings) => {
    setP(next);
    try {
      setP(await pwApi.setSettings(next));
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  return (
    <Section title="Password" icon={KeyRound} iconClass="text-sky-600" help="password">
      <Row label="Proponi di salvare le password nelle pagine web" hint="Quando accedi a un sito in una pagina web compare «Salvare la password?»">
        <input type="checkbox" className="size-4" checked={p.offer} onChange={(e) => void save({ ...p, offer: e.target.checked })} />
      </Row>
      <Row label="Dopo Touch ID restano sbloccate per" hint="In questo tempo mostri, copi e compili senza chiederlo di nuovo. Si richiudono comunque quando blocchi lo schermo del Mac.">
        <select className="field w-auto" value={p.unlockMinutes} onChange={(e) => void save({ ...p, unlockMinutes: Number(e.target.value) })}>
          {[0, 1, 5, 15, 30, 60].map((m) => (
            <option key={m} value={m}>
              {m === 0 ? "Chiedi ogni volta" : m === 1 ? "1 minuto" : `${m} minuti`}
            </option>
          ))}
        </select>
      </Row>
      {p.never.length > 0 && (
        <Row label="Siti per cui non chiedere" hint="Scelti con «Mai per questo sito». Togline uno per tornare a ricevere la proposta.">
          <div className="flex flex-wrap gap-1">
            {p.never.map((site) => (
              <button key={site} className="btn text-xs" title={`Torna a proporre il salvataggio per ${site}`} onClick={() => void save({ ...p, never: p.never.filter((x) => x !== site) })}>
                {site} ×
              </button>
            ))}
          </div>
        </Row>
      )}
    </Section>
  );
}

/** Modalità brave: kept by the backend (it applies them), on this Mac only. */
function BraveSection() {
  const [b, setB] = useState<BraveSettings | null>(null);
  const [lists, setLists] = useState({ dangerous: "", read: "", services: "" });
  const show = (v: BraveSettings) => {
    setB(v);
    setLists({ dangerous: lines(v.extraDangerous), read: lines(v.extraRead), services: lines(v.services) });
  };
  useEffect(() => {
    void braveApi.settings().then(show, () => {});
  }, []);
  if (!b) return null;
  const save = async (next: BraveSettings) => {
    try {
      show(await braveApi.saveSettings(next));
      notify("Modalità brave: impostazioni salvate");
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  const saveLists = () => void save({ ...b, extraDangerous: unlines(lists.dangerous), extraRead: unlines(lists.read), services: unlines(lists.services) });
  const num = (k: "defaultMinutes" | "maxTotalMinutes" | "maxAutoMinutes", opts: number[], fmt: (m: number) => string) => (
    <select className="field w-36" value={b[k]} onChange={(e) => void save({ ...b, [k]: Number(e.target.value) })}>
      {[...new Set([...opts, b[k]])].sort((x, y) => x - y).map((m) => (
        <option key={m} value={m}>
          {fmt(m)}
        </option>
      ))}
    </select>
  );
  const dur = (m: number) => (m < 60 ? `${m} minuti` : m % 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m / 60} ${m === 60 ? "ora" : "ore"}`);
  const area = (k: keyof typeof lists, placeholder: string) => (
    <textarea className="field h-24 w-80 font-mono text-xs" value={lists[k]} placeholder={placeholder} onChange={(e) => setLists({ ...lists, [k]: e.target.value })} onBlur={saveLists} />
  );
  return (
    <Section title="Modalità brave" icon={Flame} iconClass="text-red-600" help="agenti#modalita-brave" danger>
      <Row label="Conferma con Touch ID" hint="Per i comandi pericolosi, per attivare e per prolungare sudo senza password (o la password del Mac)">
        <input type="checkbox" className="size-4" checked={b.touchId} onChange={(e) => void save({ ...b, touchId: e.target.checked })} />
      </Row>
      <Row label="Durata proposta" hint="Quella scelta di solito nella finestra di attivazione">
        {num("defaultMinutes", [15, 30, 60, 120, 240], dur)}
      </Row>
      <Row label="Durata massima" hint="In tutto, prolunghe comprese">
        {num("maxTotalMinutes", [60, 120, 240, 480], dur)}
      </Row>
      <Row label="Approvazione automatica fino a" hint="La finestra più lunga di «Approva anche i prossimi comandi»">
        {num("maxAutoMinutes", [5, 10, 15, 30, 60], (m) => `${m} minuti`)}
      </Row>
      <Row label="Sempre pericolosi" hint="Uno per riga: se il comando contiene questo testo chiede conferma con l'avviso rosso (e Touch ID), anche con l'approvazione automatica">
        {area("dangerous", "artisan migrate\nsupervisorctl stop")}
      </Row>
      <Row label="Letture in più" hint="Uno per riga, solo il nome del comando: partono subito se usati da soli (senza sudo, pipe o redirezioni)">
        {area("read", "htop\nredis-cli")}
      </Row>
      <Row label="Comandi di «solo servizi»" hint="Percorsi completi, uno per riga (sudoers li vuole così). Skipper aggiunge da sé quello che gli serve per leggere e revocare la regola">
        {area("services", "/usr/bin/systemctl")}
      </Row>
    </Section>
  );
}

/** «Multitasking»: the personal page of the projects being developed (off by default: the sidebar of the others stays as it is). */
function ClientsSection() {
  const s = useSettings();
  const [servers, setServers] = useState<ServerConfig[]>([]);
  useEffect(() => {
    void api.listServers().then((v) => setServers(v.filter((x) => x.ssh).sort((a, b) => a.name.localeCompare(b.name))), () => {});
  }, []);
  return (
    <Section title="Multitasking" icon={FolderGit2} iconClass="text-sky-600" keys={["projectsView", "projectsDevServer", "projectsClaude"]} help="multitasking#impostazioni">
      <Row label="Pagina Multitasking" hint="Nella barra laterale: i progetti su cui lavori in parallelo (clienti, librerie come il core), ognuno con la sua cartella sul server di sviluppo, i suoi server e le sessioni tmux e Claude Code aperte. Solo per te: gli altri non la vedono.">
        <Toggle k="projectsView" />
      </Row>
      <Row label="Server di sviluppo" hint="Dove sviluppi i progetti: Skipper ci legge sessioni tmux, Claude Code e stato dei repository, e ci apre terminale e file.">
        <select className="field w-auto py-1" value={s.projectsDevServer} onChange={(e) => setSetting("projectsDevServer", e.target.value)}>
          <option value="">— nessuno —</option>
          {servers.map((x) => (
            <option key={x.id} value={x.id}>
              {x.name}
            </option>
          ))}
        </select>
      </Row>
      <Row label="Apri Claude Code con il progetto" hint="Aprendo un progetto, Skipper scrive «claude» nel suo terminale tmux. Non lo fa se nella sessione c'è già Claude Code o se sta girando altro (un editor, un comando).">
        <Toggle k="projectsClaude" />
      </Row>
    </Section>
  );
}

/** Assistente: the Claude Code of this Mac behind the ✨ buttons and the chat. */
function AiSection() {
  const s = useSettings();
  const v = useAiVersion();
  return (
    <Section title="Assistente" icon={Sparkles} iconClass="text-violet-600" keys={["aiEnabled", "aiModel", "aiMask"]} help="assistente#impostazioni">
      <Row label="Claude Code del Mac" hint="L'Assistente usa il comando claude installato sul Mac, con il tuo account.">
        <span className={`text-xs ${v ? "text-emerald-600" : v === null ? "text-amber-600" : "text-zinc-500"}`}>{v ?? (v === null ? "non trovato" : "cerco…")}</span>
        <button className="btn px-2 py-0.5 text-xs" onClick={aiRedetect}>
          Cerca di nuovo
        </button>
      </Row>
      <Row label="Assistente" hint="I pulsanti ✨ (Git, SQL, terminale, log), ⌘I e la chat ⌘J. Spento, spariscono tutti.">
        <Toggle k="aiEnabled" />
      </Row>
      <Row label="Modello" hint="Sonnet è il buon compromesso; Haiku è più veloce, Opus più accurato e lento.">
        <Seg value={s.aiModel} options={[["sonnet", "Sonnet"], ["haiku", "Haiku"], ["opus", "Opus"], ["", "Quello di Claude Code"]]} onChange={(m) => setSetting("aiModel", m)} />
      </Row>
      <Row label="Maschera i dati personali" hint="E-mail, telefoni, codici fiscali e IBAN nei log, nel terminale e nei diff diventano •••. Non vale per conflitti e query da correggere, che vanno riscritti tali e quali.">
        <Toggle k="aiMask" />
      </Row>
    </Section>
  );
}

/** «Server MCP»: the user's other MCP servers (Tracker…), in the Assistente's chat and in «Servizi MCP». */
function McpServersSection() {
  const [list, setList] = useState<McpServer[] | null>(null);
  const [importing, setImporting] = useState(false);
  const [testing, setTesting] = useState<string | null>(null);
  useEffect(() => {
    void mcpServersApi.list().then(setList, () => setList([]));
  }, []);
  if (!list) return null;
  const act = async (f: () => Promise<McpServer[]>, ok?: string) => {
    try {
      setList(await f());
      mcpServersChanged();
      if (ok) notify(ok);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  const edit = async (s?: McpServer) => {
    const http = !s || s.kind !== "stdio";
    const v = await formDialog({
      title: s ? `Server MCP «${s.name}»` : "Nuovo server MCP",
      body: http ? "Server MCP via HTTP con token Bearer. Per header diversi, server SSE o avviati con un comando usa «JSON»." : "Server avviato con un comando: si modifica con «JSON».",
      fields: [
        { name: "name", label: "Nome (lettere, cifre, - e _)", value: s?.name ?? "", placeholder: "tracker" },
        ...(http
          ? [
              { name: "url", label: "URL", value: s?.target ?? "", placeholder: "https://…/mcp" },
              { name: "token", label: s ? "Token Bearer (vuoto: resta quello salvato)" : "Token Bearer", secret: true, placeholder: s?.auth ? "••••••••" : "" },
            ]
          : []),
        { name: "enabled", label: "Attivo nella chat e in Servizi MCP", checkbox: true, value: !s || s.enabled ? "1" : "" },
      ],
      confirmLabel: "Salva",
    });
    if (!v) return;
    await act(() => mcpServersApi.save({ id: s?.id, name: v.name.trim(), enabled: v.enabled === "1", url: http ? v.url.trim() : undefined, token: http && (v.token.trim() || !s) ? v.token.trim() : undefined }), "Server MCP salvato: vale dalla prossima chat");
  };
  const editJson = async (s?: McpServer) => {
    let current = '{\n  "type": "http",\n  "url": "https://…/mcp",\n  "headers": { "Authorization": "Bearer …" }\n}';
    if (s) {
      try {
        current = await mcpServersApi.config(s.id);
      } catch (e) {
        return notify(toAppError(e).message, "err");
      }
    }
    const v = await formDialog({
      title: s ? `JSON di «${s.name}»` : "Nuovo server MCP (JSON)",
      body: "La configurazione come in Claude Code (~/.claude.json): type http, sse o stdio; url e headers, oppure command, args ed env. Contiene il token: non condividerla.",
      fields: [
        { name: "name", label: "Nome", value: s?.name ?? "" },
        { name: "config", label: "Configurazione", value: current, multiline: true },
      ],
      confirmLabel: "Salva",
    });
    if (!v) return;
    await act(() => mcpServersApi.save({ id: s?.id, name: v.name.trim(), enabled: s?.enabled ?? true, config: v.config }), "Server MCP salvato: vale dalla prossima chat");
  };
  const test = async (s: McpServer) => {
    setTesting(s.id);
    try {
      const tools = await mcpServersApi.tools(s.id);
      notify(`«${s.name}» risponde: ${tools.length} strumenti`);
    } catch (e) {
      notify(`«${s.name}»: ${toAppError(e).message}`, "err");
    } finally {
      setTesting(null);
    }
  };
  // «Scritture con conferma»: the tools that only read stay free (http servers: their list is read).
  const setDefaultPerm = async (s: McpServer, d: "allow" | "ask") => {
    const perms = { ...(s.perms ?? {}) };
    if (d === "ask" && s.kind === "http") {
      try {
        for (const t of await mcpServersApi.tools(s.id)) if (t.annotations?.readOnlyHint && !perms[t.name]) perms[t.name] = "allow";
      } catch {
        /* unreachable: every tool asks */
      }
    }
    await act(() => mcpServersApi.setPerms(s.id, d, perms), d === "ask" ? "Gli strumenti che modificano chiederanno conferma" : "Strumenti consentiti senza conferma (tranne quelli impostati uno per uno)");
  };
  const remove = async (s: McpServer) => {
    if (!(await confirmDialog({ title: `Togliere «${s.name}»?`, body: "La configurazione e il token vengono cancellati da Skipper (non da Claude Code).", confirmLabel: "Togli", danger: true }))) return;
    await act(() => mcpServersApi.remove(s.id), "Server MCP tolto");
  };
  return (
    <Section title="Server MCP" icon={Bot} iconClass="text-violet-600" help="assistente#server-mcp">
      <div className="px-4 py-2 text-xs text-zinc-500">
        Altri server MCP (per esempio il gestionale dei task): la chat dell'Assistente li usa senza chiedere conferma, anche per gli strumenti che scrivono; quelli HTTP si usano anche da Servizi MCP, senza Claude. I token restano nella cassaforte di Skipper.
      </div>
      {list.map((s) => (
        <div key={s.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 px-4 py-2">
          <input type="checkbox" className="size-4" checked={s.enabled} title={s.enabled ? "Attivo: spegni" : "Spento: attiva"} onChange={(e) => void act(() => mcpServersApi.enable(s.id, e.target.checked))} />
          <div className="min-w-48 flex-1">
            <div className="flex items-center gap-1.5">
              <span className="font-medium">{s.name}</span>
              <span className="rounded bg-zinc-100 px-1 text-[10px] text-zinc-600 uppercase dark:bg-zinc-800 dark:text-zinc-300">{s.kind}</span>
              {s.imported && <span className="text-[11px] text-zinc-500">da Claude Code</span>}
              {s.envVars && <span className="text-[11px] text-amber-600">contiene {"${…}"}: sostituisci con i valori</span>}
              {s.kind !== "stdio" && !s.auth && <span className="text-[11px] text-zinc-500">senza token</span>}
            </div>
            <div className="truncate font-mono text-[11px] text-zinc-500">{s.target}</div>
          </div>
          <div className="flex items-center gap-1">
            <select
              className="field py-0.5 text-xs"
              value={s.defaultPerm ?? "allow"}
              title="Cosa possono fare la chat, i box e le azioni con gli strumenti di questo server (per strumento: Servizi MCP → Strumenti)"
              onChange={(e) => void setDefaultPerm(s, e.target.value as "allow" | "ask")}
            >
              <option value="allow">Tutto consentito</option>
              <option value="ask">Scritture con conferma</option>
            </select>
            {s.kind === "http" && (
              <button className="btn px-2 py-0.5 text-xs" disabled={testing === s.id} onClick={() => void test(s)} title="Si collega e conta gli strumenti">
                {testing === s.id && <Loader2 className="size-3 animate-spin" />} Prova
              </button>
            )}
            <button className="btn px-2 py-0.5 text-xs" onClick={() => void edit(s)}>
              Modifica
            </button>
            <button className="btn px-2 py-0.5 text-xs" onClick={() => void editJson(s)}>
              JSON
            </button>
            <button className="btn px-2 py-0.5 text-xs" onClick={() => void remove(s)}>
              Togli
            </button>
          </div>
        </div>
      ))}
      <Row label={list.length ? "Aggiungi" : "Nessun server MCP"} hint="Importa quelli già configurati in Claude Code su questo Mac, o inseriscine uno">
        <button className="btn" onClick={() => setImporting(true)}>
          Importa da Claude Code
        </button>
        <button className="btn" onClick={() => void edit()}>
          Nuovo
        </button>
        <button className="btn" onClick={() => void editJson()}>
          Nuovo (JSON)
        </button>
      </Row>
      {importing && <McpImportDialog onClose={() => setImporting(false)} onDone={(all) => (setList(all), mcpServersChanged())} />}
    </Section>
  );
}

/** «Memoria dell'Assistente»: the general part and one per MCP server, as the chats saved them; editable. */
function MemorySection() {
  const [m, setM] = useState<AiMemory | null>(null);
  const [servers, setServers] = useState<McpServer[]>([]);
  // What is being typed, per part ("" = general): saved when leaving the field.
  const [draft, setDraft] = useState<Record<string, string>>({});
  useEffect(() => {
    const load = () => void aiMemoryApi.get().then((v) => (setM(v), setDraft({})), () => {});
    load();
    void mcpServersApi.list().then(setServers, () => {});
    const un = listen(AI_MEMORY_EVENT, load);
    return () => void un.then((f) => f()).catch(() => {});
  }, []);
  if (!m) return null;
  const value = (id: string) => draft[id] ?? (id ? (m.servers[id] ?? "") : m.general);
  const commit = async (id: string) => {
    if (draft[id] === undefined) return;
    const next: AiMemory = id ? { ...m, servers: { ...m.servers, [id]: draft[id] } } : { ...m, general: draft[id] };
    try {
      await aiMemoryApi.save(next);
      setM(await aiMemoryApi.get());
      setDraft(({ [id]: _, ...rest }) => rest);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  const area = (id: string, label: string, hint: string) => {
    const v = value(id);
    return (
      <div key={id || "general"} className="px-4 py-2">
        <div className="flex items-baseline gap-2">
          <span>{label}</span>
          <span className="flex-1 text-xs text-zinc-500">{hint}</span>
          <span className={`text-[11px] ${v.length > AI_MEMORY_MAX ? "text-red-600" : "text-zinc-400"}`}>
            {v.length}/{AI_MEMORY_MAX}
          </span>
        </div>
        <textarea className="field mt-1 min-h-16 w-full font-mono text-xs" rows={Math.min(10, Math.max(2, v.split("\n").length + 1))} placeholder="- Rispondi in modo breve" value={v} onChange={(e) => setDraft((d) => ({ ...d, [id]: e.target.value }))} onBlur={() => void commit(id)} />
      </div>
    );
  };
  return (
    <Section title="Memoria" icon={Brain} iconClass="text-violet-600" help="assistente#memoria">
      <div className="px-4 py-2 text-xs text-zinc-500">Le regole e le preferenze che hai chiesto alla chat di ricordare («ricordati che…», «non … mai»): ogni chat dell'Assistente le riceve all'avvio. Le aggiunge la chat stessa; qui le correggi o le togli.</div>
      {area("", "Generale", "Per tutte le chat")}
      {servers.map((s) => area(s.id, s.name, "Solo nelle chat che usano questo servizio"))}
    </Section>
  );
}

/** «Ore lavorate»: working hours and sources of `worklog_hours`, the tasks remembered per project. */
function WorklogSection() {
  const [s, setS] = useState<WorklogSettings | null>(null);
  const [servers, setServers] = useState<ServerConfig[]>([]);
  const [slots, setSlots] = useState("");
  const [excl, setExcl] = useState("");
  useEffect(() => {
    void worklogApi.settings().then((v) => (setS(v), setSlots(v.schedule.slots.map(([a, b]) => `${a}-${b}`).join(", ")), setExcl((v.excluded ?? []).join(", "))), () => {});
    void api.listServers().then((v) => setServers(v.filter((x) => x.ssh)), () => {});
  }, []);
  if (!s) return null;
  const save = async (next: WorklogSettings) => {
    try {
      await worklogApi.saveSettings(next);
      setS(next);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  const sch = s.schedule;
  const setSch = (p: Partial<typeof sch>) => void save({ ...s, schedule: { ...sch, ...p } });
  const saveSlots = () => {
    const out: [string, string][] = [];
    for (const part of slots.split(",").map((x) => x.trim()).filter(Boolean)) {
      const m = part.match(/^(\d{1,2}):(\d{2})\s*-\s*(\d{1,2}):(\d{2})$/);
      if (!m) return notify("Fasce non valide: per esempio 09:00-13:00, 14:00-18:00", "err");
      out.push([`${m[1].padStart(2, "0")}:${m[2]}`, `${m[3].padStart(2, "0")}:${m[4]}`]);
    }
    if (out.length && JSON.stringify(out) !== JSON.stringify(sch.slots)) setSch({ slots: out });
  };
  const saveExcl = () => {
    const next = [...new Set(excl.split(",").map((x) => x.trim()).filter(Boolean))];
    if (JSON.stringify(next) !== JSON.stringify(s.excluded ?? [])) void save({ ...s, excluded: next });
  };
  const toggleSource = (id: string) => void save({ ...s, sources: s.sources.includes(id) ? s.sources.filter((x) => x !== id) : [...s.sources, id] });
  const num = (v: number, set: (n: number) => void) => <input className="field w-16 text-xs" type="number" min={1} defaultValue={v} onBlur={(e) => Number(e.target.value) > 0 && Number(e.target.value) !== v && set(Number(e.target.value))} />;
  const days = ["lun", "mar", "mer", "gio", "ven", "sab", "dom"];
  return (
    <Section title="Ore lavorate" icon={Sparkles} iconClass="text-violet-600" help="ore-lavorate">
      <div className="px-4 py-2 text-xs text-zinc-500">Le ore che Claude Code (dal terminale con l'Accesso da Claude Code, o nella chat) ricava dalle tue sessioni per proporti le registrazioni: «proponimi le ore di oggi da registrare in Tracker».</div>
      <Row label="Giorni di lavoro">
        {days.map((d, i) => (
          <label key={d} className="flex items-center gap-1 text-xs whitespace-nowrap">
            <input type="checkbox" checked={sch.days.includes(i + 1)} onChange={() => setSch({ days: sch.days.includes(i + 1) ? sch.days.filter((x) => x !== i + 1) : [...sch.days, i + 1].sort() })} />
            {d}
          </label>
        ))}
      </Row>
      <Row label="Fasce orarie" hint="Solo il tempo in queste fasce conta">
        <input className="field w-52 font-mono text-xs" value={slots} onChange={(e) => setSlots(e.target.value)} onBlur={saveSlots} onKeyDown={(e) => e.key === "Enter" && saveSlots()} />
      </Row>
      <Row label="Massimo al giorno (minuti)">{num(sch.maxDayMin, (n) => setSch({ maxDayMin: n }))}</Row>
      <Row label="Pausa, coda, arrotondamento (minuti)" hint="Pausa: due messaggi più distanti di così sono una pausa. Coda: tempo contato dopo l'ultimo messaggio di un blocco. Arrotondamento delle ore">
        {num(sch.gapMin, (n) => setSch({ gapMin: n }))}
        {num(sch.tailMin, (n) => setSch({ tailMin: n }))}
        {num(sch.roundMin, (n) => setSch({ roundMin: n }))}
      </Row>
      {/* Many servers: the list goes on its own lines, under the label, and wraps. */}
      <div className="px-4 py-2">
        <div>Dove lavora Claude Code</div>
        <div className="text-xs text-zinc-500">Sui server si leggono via SSH, con python3, solo orari, cartelle, branch e titoli delle sessioni</div>
        <div className="mt-1.5 flex flex-wrap gap-x-4 gap-y-1">
          {[{ id: "local", name: "Questo Mac" }, ...servers].map((sv) => (
            <label key={sv.id} className="flex items-center gap-1 text-xs whitespace-nowrap">
              <input type="checkbox" checked={s.sources.includes(sv.id)} onChange={() => toggleSource(sv.id)} />
              {sv.name}
            </label>
          ))}
        </div>
      </div>
      <Row label="Progetti esclusi" hint="Mai contati: il nome di una cartella del percorso (progetto-x) o un percorso intero, separati da virgole. Anche la chat li aggiunge se le dici di non considerare un progetto">
        <input className="field w-52 font-mono text-xs" placeholder="progetto-x, blog" value={excl} onChange={(e) => setExcl(e.target.value)} onBlur={saveExcl} onKeyDown={(e) => e.key === "Enter" && saveExcl()} />
      </Row>
      <Row label="Riepilogo a fine giornata" hint="Nei giorni di lavoro, alla fine dell'ultima fascia, una notifica con le ore di oggi ancora da registrare; dalla notifica in Skipper le registri con l'Assistente. Solo se c'è qualcosa da registrare, una volta al giorno">
        <input type="checkbox" className="size-4" checked={!!s.reminder} onChange={(e) => void save({ ...s, reminder: e.target.checked })} />
      </Row>
      {Object.entries(s.mappings).map(([k, t]) => (
        <Row key={k} label={t.name || `#${t.id}`} hint={`Task ricordato per ${k.replace("#", " · ")}`}>
          <button
            className="btn px-2 py-0.5 text-xs"
            onClick={() => {
              const m = { ...s.mappings };
              delete m[k];
              void save({ ...s, mappings: m });
            }}
          >
            Dimentica
          </button>
        </Row>
      ))}
    </Section>
  );
}

/** «Accesso da Claude Code»: Skipper as an MCP server of the Claude Code used every day. */
function ClaudeAccessSection() {
  const [st, setSt] = useState<McpExternalStatus | null>(null);
  const [port, setPort] = useState("");
  const [busy, setBusy] = useState(false);
  const show = (v: McpExternalStatus) => {
    setSt(v);
    setPort(String(v.port));
  };
  useEffect(() => {
    void mcpExternalApi.status().then(show, () => {});
    // The calls counter while the page is open.
    const iv = window.setInterval(() => void mcpExternalApi.status().then(setSt, () => {}), 5000);
    return () => window.clearInterval(iv);
  }, []);
  if (!st) return null;
  const act = async (f: () => Promise<McpExternalStatus | void>, ok?: string) => {
    setBusy(true);
    try {
      const v = await f();
      if (v) show(v);
      if (v && v.error) notify(`Accesso da Claude Code: ${v.error}`, "err");
      else if (ok) notify(ok);
    } catch (e) {
      notify(toAppError(e).message, "err");
    } finally {
      setBusy(false);
    }
  };
  const savePort = () => {
    const n = Number(port);
    if (n === st.port) return;
    if (!Number.isInteger(n) || n < 1024 || n > 65535) {
      notify("Porta non valida: da 1024 a 65535", "err");
      setPort(String(st.port));
      return;
    }
    void act(() => mcpExternalApi.set({ enabled: st.enabled, port: n, context: st.context, propose: st.propose, procedures: st.procedures, prodGuard: st.prodGuard }), st.enabled ? (st.plugin ? "Porta cambiata anche nel plugin: riavvia le sessioni di Claude Code" : "Porta cambiata: registra di nuovo Skipper in Claude Code") : undefined);
  };
  return (
    <Section title="Accesso da Claude Code" icon={Bot} iconClass="text-violet-600" help="agenti#accesso-da-claude-code">
      <Row label="Strumenti di Skipper in Claude Code" hint="Il Claude Code che usi nei tuoi progetti risponde sull'uso di Skipper (dal manuale), legge in sola lettura i server con l'accesso degli agenti attivo (database, Redis, log, stato, commit), usa le Note e ti passa query, comandi e testi aprendoli in Skipper senza eseguirli. Solo da questo Mac e solo mentre Skipper è aperto">
        <input type="checkbox" className="size-4" checked={st.enabled} disabled={busy} onChange={(e) => void act(() => mcpExternalApi.set({ enabled: e.target.checked, port: st.port, context: st.context, propose: st.propose, procedures: st.procedures, prodGuard: st.prodGuard }), e.target.checked ? "Accesso da Claude Code attivo" : "Accesso da Claude Code spento")} />
      </Row>
      {st.enabled && (
        <Row label="Vede cosa hai aperto" hint="Claude Code può leggere cosa hai in primo piano, le ultime righe dei terminali aperti in Skipper e i Testi, con dati personali e password mascherati. Così capisce «l'errore che vedo» senza che tu lo copi. Le sessioni già aperte lo vedono dopo un riavvio">
          <input type="checkbox" className="size-4" checked={st.context} disabled={busy} onChange={(e) => void act(() => mcpExternalApi.set({ enabled: st.enabled, port: st.port, context: e.target.checked, propose: st.propose, procedures: st.procedures, prodGuard: st.prodGuard }), e.target.checked ? "Claude Code ora vede cosa hai aperto in Skipper" : "Claude Code non vede più cosa hai aperto")} />
        </Row>
      )}
      {st.enabled && (
        <Row label="Propone modifiche" hint="Claude Code può proporre modifiche sui server con l'accesso degli agenti attivo: SQL, Redis, file dell'applicazione, richieste API che scrivono. Ognuna compare qui in Skipper con l'anteprima e parte solo se la approvi; niente shell. Le sessioni già aperte lo vedono dopo un riavvio">
          <input type="checkbox" className="size-4" checked={st.propose} disabled={busy} onChange={(e) => void act(() => mcpExternalApi.set({ enabled: st.enabled, port: st.port, context: st.context, propose: e.target.checked, procedures: st.procedures, prodGuard: st.prodGuard }), e.target.checked ? "Claude Code ora può proporre modifiche: le approvi in Skipper" : "Claude Code non propone più modifiche")} />
        </Row>
      )}
      {st.enabled && (
        <Row label="Procedure" hint="Claude Code può usare le procedure di Skipper sui server con l'accesso degli agenti: le legge, prepara i valori (per esempio da un Excel), li controlla a vuoto e ti manda il lotto. Le esecuzioni partono solo con «Approva ed esegui» in Skipper; le password le genera Skipper e Claude Code non le vede. Indipendente da «Propone modifiche»">
          <input type="checkbox" className="size-4" checked={st.procedures} disabled={busy} onChange={(e) => void act(() => mcpExternalApi.set({ enabled: st.enabled, port: st.port, context: st.context, propose: st.propose, procedures: e.target.checked, prodGuard: st.prodGuard }), e.target.checked ? "Claude Code ora può usare le procedure: i lotti li approvi in Skipper" : "Claude Code non usa più le procedure")} />
        </Row>
      )}
      {st.enabled && (
        <Row label="Controllo dei comandi di produzione" hint="Con il plugin installato, quando Claude Code sul Mac sta per lanciare ssh, scp, rsync o sftp verso un server di produzione di Skipper (anche con un alias di ~/.ssh/config), il comando aspetta che tu lo consenta qui; consentito o rifiutato, finisce nel registro produzione. È una rete di sicurezza, non una barriera: con Skipper chiuso Claude Code chiede come sempre">
          <input type="checkbox" className="size-4" checked={st.prodGuard} disabled={busy} onChange={(e) => void act(() => mcpExternalApi.set({ enabled: st.enabled, port: st.port, context: st.context, propose: st.propose, procedures: st.procedures, prodGuard: e.target.checked }), e.target.checked ? "I comandi di Claude Code verso la produzione ora aspettano il tuo consenso" : "Controllo dei comandi di produzione spento")} />
        </Row>
      )}
      <Row label="Porta" hint={`Su 127.0.0.1, non raggiungibile da altri computer${st.enabled ? (st.listening ? ` · in ascolto · ${st.calls} chiamate, ${st.servers} server letti` : ` · non in ascolto${st.error ? `: ${st.error}` : ""}`) : ""}`}>
        <input className="field w-24 font-mono text-xs" value={port} onChange={(e) => setPort(e.target.value)} onBlur={savePort} onKeyDown={(e) => e.key === "Enter" && savePort()} />
      </Row>
      {st.command && (
        <Row
          label="Plugin di Claude Code"
          hint={`${st.plugin ? "Installato: porta, token e nuove versioni di Skipper lo aggiornano da soli. " : ""}Una volta sola, per tutti i progetti: il plugin «skipper» con gli strumenti e le istruzioni su quando usarli (/skipper:come-si-fa, /skipper:indagine). In alternativa il comando registra solo il server MCP: contiene il token, non condividerlo. I permessi scritti per mcp__connector__ vanno riscritti per mcp__plugin_skipper_skipper__`}
        >
          <button className="btn" disabled={busy} onClick={() => void act(async () => void (await mcpExternalApi.register()), "Plugin di Skipper installato in Claude Code: riavvia le sessioni aperte")}>
            {st.plugin ? "Reinstalla" : "Aggiungi a Claude Code"}
          </button>
          <button className="btn" onClick={() => void clipboardWrite(st.command!).then(() => notify("Comando copiato"))}>
            Copia il comando
          </button>
        </Row>
      )}
      {st.enabled && (
        <Row label="Nuovo token" hint={st.plugin ? "Il token attuale smette di funzionare; il plugin riceve quello nuovo (riavvia le sessioni di Claude Code)" : "Il token attuale smette di funzionare: Claude Code va registrato di nuovo"}>
          <button
            className="btn"
            disabled={busy}
            onClick={() =>
              void (async () => {
                if (!(await confirmDialog({ title: "Rigenerare il token?", body: st.plugin ? "Le sessioni di Claude Code aperte smettono di usare Skipper finché non le riavvii." : "Claude Code non potrà più usare Skipper finché non lo registri di nuovo.", confirmLabel: "Rigenera", danger: true }))) return;
                await act(() => mcpExternalApi.regenerate(), st.plugin ? "Token rigenerato, anche nel plugin: riavvia le sessioni di Claude Code" : "Token rigenerato: registra di nuovo Skipper in Claude Code");
              })()
            }
          >
            Rigenera
          </button>
        </Row>
      )}
    </Section>
  );
}

/** Google account of this Mac (Gmail, read only): «Da Gmail…» in Nuova indagine. */
function GoogleSection() {
  const [st, setSt] = useState<GoogleStatus | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [id, setId] = useState("");
  const [secret, setSecret] = useState("");
  const [showClient, setShowClient] = useState(false);
  useEffect(() => {
    void googleApi.status().then(setSt, () => {});
  }, []);
  if (!st) return null;
  const act = async (what: string, f: () => Promise<GoogleStatus>, ok?: string) => {
    setBusy(what);
    try {
      setSt(await f());
      if (ok) notify(ok);
    } catch (e) {
      notify(`Google: ${toAppError(e).message}`, "err");
    } finally {
      setBusy(null);
    }
  };
  const clientRows = !st.builtin || st.ownClient || showClient;
  return (
    <Section title="Google" icon={Mail} iconClass="text-red-500" help="agenti#da-gmail">
      <Row label="Account Google" hint={st.email ? `Collegato come ${st.email}: Skipper legge la posta (solo lettura) per «Da Gmail…» in Nuova indagine. Il permesso resta su questo Mac, mai nel team` : st.configured ? "Per creare un'indagine da una mail del cliente (Nuova indagine → Da Gmail…). Si apre la pagina di Google nel browser: Skipper chiede solo di leggere la posta" : "Inserisci prima il client OAuth qui sotto"}>
        {st.email ? (
          <button className="btn" disabled={!!busy} onClick={() => void act("disconnect", googleApi.disconnect, "Account Google scollegato")}>
            Scollega
          </button>
        ) : (
          <button className="btn btn-primary" disabled={!!busy || !st.configured} onClick={() => void act("connect", googleApi.connect, "Account Google collegato")}>
            {busy === "connect" ? <Loader2 className="size-4 animate-spin" /> : <Mail className="size-4" />} Collega account Google
          </button>
        )}
      </Row>
      {busy === "connect" && <p className="px-4 pb-2 text-xs text-zinc-500">Consenti l'accesso nella pagina di Google che si è aperta nel browser, poi torna qui (entro 5 minuti).</p>}
      {st.email && !st.calendar && (
        <Row label="Calendario" hint="L'account è stato collegato prima del calendario: ricollegalo per dare a Skipper anche i calendari (manutenzioni, interventi, impegni di oggi)">
          <button className="btn" disabled={!!busy} onClick={() => void act("connect", googleApi.connect, "Account Google ricollegato")}>
            Ricollega
          </button>
        </Row>
      )}
      {st.email && st.calendar && <CalendarRows />}
      {st.email && <MailCleanRows />}
      {st.email && <HelpdeskRows />}
      {clientRows ? (
        <Row label="Client OAuth" hint={st.ownClient ? "Client inserito su questo Mac (ID e segreto nel portachiavi). Rimuovendolo si torna a quello di Skipper, se c'è" : "Del progetto Google Cloud della tua organizzazione: «ID client» e «Client secret» del client di tipo App desktop. Cambiandolo l'account va ricollegato"}>
          {st.ownClient ? (
            <button className="btn" disabled={!!busy} onClick={() => void act("client", () => googleApi.setClient("", ""), "Project rimosso")}>
              Rimuovi
            </button>
          ) : (
            <>
              <input className="field w-56 font-mono text-xs" value={id} onChange={(e) => setId(e.target.value)} placeholder="….apps.googleusercontent.com" />
              <input type="password" className="field w-40 font-mono text-xs" value={secret} onChange={(e) => setSecret(e.target.value)} placeholder="Project secret" />
              <button
                className="btn"
                disabled={!!busy || !id.trim() || !secret.trim()}
                onClick={() =>
                  void act("client", () => googleApi.setClient(id, secret), "Project Google salvato").then(() => {
                    setId("");
                    setSecret("");
                  })
                }
              >
                Salva
              </button>
            </>
          )}
        </Row>
      ) : (
        <div className="px-4 pb-2">
          <button className="text-xs text-sky-600 hover:underline" onClick={() => setShowClient(true)}>
            Usa un altro client OAuth…
          </button>
        </div>
      )}
    </Section>
  );
}

/** «Ripulisci le mail con Claude»: signatures and useless images out of a mail from Gmail. */
function MailCleanRows() {
  const [c, setC] = useState<MailCleanSettings | null>(null);
  useEffect(() => {
    void googleApi.cleanSettings().then(setC, () => {});
  }, []);
  if (!c) return null;
  const save = (patch: Partial<MailCleanSettings>) => {
    const next = { ...c, ...patch };
    setC(next);
    void googleApi.saveCleanSettings(next).catch((e) => notify(toAppError(e).message, "err"));
  };
  return (
    <Row label="Ripulisci le mail con Claude" hint="Prendendo una mail per un'indagine (Da Gmail…, richieste da helpdesk), Claude guarda le immagini e scarta loghi, icone e firme grafiche, e toglie la firma da ogni messaggio. Avvisi legali e privacy si tolgono comunque. Il testo va a Claude mascherato, le immagini così come sono">
      <label className="flex items-center gap-1 text-xs">
        <input type="checkbox" checked={c.enabled} onChange={(e) => save({ enabled: e.target.checked })} /> attiva
      </label>
      {c.enabled && (
        <select className="field w-40" value={c.model} onChange={(e) => save({ model: e.target.value })}>
          <option value="haiku">Haiku</option>
          <option value="sonnet">Sonnet</option>
          <option value="opus">Opus</option>
          <option value="">Quello di Claude Code</option>
        </select>
      )}
    </Row>
  );
}

/** «Richieste da helpdesk»: the group's mails classified by Claude (see `helpdesk.rs`). */
function HelpdeskRows() {
  const [h, setH] = useState<HelpdeskSettings | null>(null);
  const [address, setAddress] = useState("");
  useEffect(() => {
    void helpdeskApi.settings().then((v) => {
      setH(v);
      setAddress(v.address);
    }, () => {});
  }, []);
  if (!h) return null;
  const save = (patch: Partial<HelpdeskSettings>) => {
    const next = { ...h, ...patch };
    setH(next);
    void helpdeskApi.saveSettings(next).catch((e) => notify(toAppError(e).message, "err"));
  };
  return (
    <>
      <Row label="Richieste da helpdesk" hint="Ogni 2 minuti Skipper guarda le mail arrivate al gruppo e Claude riconosce le richieste di assistenza e il server del cliente: compare una pillola per avviare l'indagine. La classifica la fa il primo Mac che vede la mail e la condivide con il team (testo mascherato, archivio cifrato)">
        <label className="flex items-center gap-1 text-xs">
          <input type="checkbox" checked={h.enabled} onChange={(e) => save({ enabled: e.target.checked })} /> attive
        </label>
        <input className="field w-56 font-mono text-xs" value={address} onChange={(e) => setAddress(e.target.value)} onBlur={() => address.trim() !== h.address && save({ address: address.trim() })} placeholder="helpdesk@example.com" />
      </Row>
      {h.enabled && (
        <Row label="Modello della classifica" hint="Haiku basta e consuma poco dell'abbonamento di Claude">
          <select className="field w-40" value={h.model} onChange={(e) => save({ model: e.target.value })}>
            <option value="haiku">Haiku</option>
            <option value="sonnet">Sonnet</option>
            <option value="opus">Opus</option>
            <option value="">Quello di Claude Code</option>
          </select>
        </Row>
      )}
    </>
  );
}

/** The calendars of maintenance windows, interventions and the Home. */
function CalendarRows() {
  const [cals, setCals] = useState<CalendarInfo[] | null>(null);
  const [cs, setCs] = useState<CalendarSettings | null>(null);
  useEffect(() => {
    void googleApi.calendars().then(setCals, (e) => notify(`Google Calendar: ${toAppError(e).message}`, "err"));
    void googleApi.calendarSettings().then(setCs, () => {});
  }, []);
  if (!cals || !cs) return null;
  const save = (patch: Partial<CalendarSettings>) =>
    void googleApi.setCalendarSettings({ ...cs, ...patch }).then(setCs, (e) => notify(toAppError(e).message, "err"));
  const writable = cals.filter((c) => c.writable);
  const pick = (value: string | null, onChange: (v: string | null) => void) => (
    <select className="field w-56" value={value ?? ""} onChange={(e) => onChange(e.target.value || null)}>
      <option value="">Nessuno</option>
      {writable.map((c) => (
        <option key={c.id} value={c.id}>
          {c.name}
          {c.primary ? " (principale)" : ""}
        </option>
      ))}
    </select>
  );
  const home = cs.homeCals.length ? cs.homeCals : cals.filter((c) => c.primary).map((c) => c.id);
  return (
    <>
      <Row label="Calendario delle manutenzioni" hint="Condiviso con il team. Una manutenzione messa in Skipper diventa l'evento «🔧 [Server] nota»; un evento con «[Nome del server]» nel titolo mette il server in manutenzione per la sua durata, anche sui Mac dei colleghi">
        {pick(cs.maintenanceCal, (v) => save({ maintenanceCal: v }))}
      </Row>
      <Row label="Calendario degli interventi" hint="Alla revoca o scadenza di sudo senza password, l'intervento come evento: durata reale, riassunto dell'agente e comandi">
        <label className="flex items-center gap-1 text-xs">
          <input type="checkbox" checked={cs.interventionsAuto} onChange={(e) => save({ interventionsAuto: e.target.checked })} /> da solo
        </label>
        {pick(cs.interventionsCal, (v) => save({ interventionsCal: v }))}
      </Row>
      <Row label="Impegni nella Home" hint="I calendari dei prossimi impegni di oggi, nella Home">
        <div className="flex max-w-72 flex-col gap-0.5">
          {cals.map((c) => (
            <label key={c.id} className="flex items-center gap-1.5 text-xs">
              <input type="checkbox" checked={home.includes(c.id)} onChange={(e) => save({ homeCals: e.target.checked ? [...home, c.id] : home.filter((x) => x !== c.id) })} />
              <span className="truncate">{c.name}</span>
            </label>
          ))}
        </div>
      </Row>
    </>
  );
}

/** A token kept in the keychain: shown as stored, replaced or forgotten. */
function TokenField({ kind, stored, placeholder, onSaved }: { kind: "ntfy" | "netbird"; stored: boolean; placeholder: string; onSaved: (msg: { ok: boolean; text: string }) => void }) {
  const [v, setV] = useState("");
  const save = async (value: string) => {
    try {
      await monitorApi.setToken(kind, value);
      setV("");
      await refreshMonitor();
      onSaved({ ok: true, text: value ? "Token salvato nel portachiavi" : "Token rimosso" });
    } catch (e) {
      onSaved({ ok: false, text: toAppError(e).message });
    }
  };
  return (
    <>
      <input type="password" className="field w-56 font-mono text-xs" value={v} placeholder={stored ? "•••••••• (nel portachiavi)" : placeholder} onChange={(e) => setV(e.target.value)} onKeyDown={(e) => e.key === "Enter" && v && void save(v)} />
      <button className="btn" disabled={!v} onClick={() => void save(v)}>
        Salva
      </button>
      {stored && (
        <button className="btn" onClick={() => void save("")} title="Toglie il token dal portachiavi">
          Rimuovi
        </button>
      )}
    </>
  );
}

/** Google Chat: alerts of the monitor and of brave mode in the space of each workspace (webhooks in the vault). */
function GchatSection() {
  const mon = useMonitor();
  const [groups, setGroups] = useState<string[]>([]);
  const [hooks, setHooks] = useState<string[] | null>(null);
  const [edit, setEdit] = useState<Record<string, string>>({});
  useEffect(() => {
    void api.listServers().then((l) => setGroups([...new Set(l.map((s) => s.group.trim()).filter(Boolean))].sort((a, b) => a.localeCompare(b))), () => {});
    void monitorApi.gchatWebhooks().then(setHooks, () => setHooks([]));
  }, []);
  const g = mon?.settings.gchat;
  if (!mon || !g || !hooks) return null;
  const save = (patch: Partial<GchatSettings>) => updateMonitorSettings({ gchat: { ...g, ...patch } }).catch((e) => notify(toAppError(e).message, "err"));
  const ev = (k: keyof GchatSettings, label: string) => (
    <label className="flex items-center gap-1 text-xs">
      <input type="checkbox" checked={!!g[k]} onChange={(e) => void save({ [k]: e.target.checked })} /> {label}
    </label>
  );
  const setHook = async (group: string, url: string) => {
    try {
      setHooks(await monitorApi.gchatSetWebhook(group, url));
      setEdit((e) => ({ ...e, [group]: "" }));
      notify(url ? "Spazio salvato nel portachiavi" : "Spazio rimosso");
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  const test = async (group: string) => {
    try {
      await monitorApi.gchatTest(group);
      notify("Messaggio di prova inviato");
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  const row = (group: string) => {
    const has = hooks.includes(group);
    const v = edit[group] ?? "";
    return (
      <Row key={group || "-"} label={group || "Predefinito"} hint={group ? (has ? "Spazio del workspace" : hooks.includes("") ? "Usa lo spazio predefinito" : "Nessuno spazio: niente messaggi") : "Per i workspace senza uno spazio proprio"}>
        <input type="password" className="field w-56 font-mono text-xs" value={v} placeholder={has ? "•••••••• (nel portachiavi)" : "https://chat.googleapis.com/v1/spaces/…"} onChange={(e) => setEdit((x) => ({ ...x, [group]: e.target.value }))} onKeyDown={(e) => e.key === "Enter" && v.trim() && void setHook(group, v)} />
        <button className="btn" disabled={!v.trim()} onClick={() => void setHook(group, v)}>
          Salva
        </button>
        {has && (
          <>
            <button className="btn" onClick={() => void test(group)}>
              Prova
            </button>
            <button className="btn" onClick={() => void setHook(group, "")} title="Toglie il webhook dal portachiavi">
              Rimuovi
            </button>
          </>
        )}
      </Row>
    );
  };
  return (
    <Section title="Google Chat" icon={MessagesSquare} help="multi-cliente#google-chat">
      <Row label="Questo Mac pubblica su Google Chat" hint="Gli allarmi vanno nello spazio del workspace del server (o in quello predefinito). Attivalo su un solo Mac del team, altrimenti arrivano doppi. A Mac spento o in stop non parte nulla">
        <input type="checkbox" className="size-4" checked={g.enabled} onChange={(e) => void save({ enabled: e.target.checked })} />
      </Row>
      <Row label="Cosa pubblicare">
        <div className="flex flex-wrap gap-x-3 gap-y-1">
          {ev("problems", "problemi e attenzione")}
          {ev("recovered", "ritorno a posto")}
          {ev("disk", "disco in esaurimento")}
          {ev("brave", "modalità brave")}
          {ev("maintenance", "inizio e fine manutenzione")}
        </div>
      </Row>
      <p className="px-4 pt-2 text-xs text-zinc-500">Webhook degli spazi: in Google Chat, nello spazio → nome dello spazio → App e integrazioni → Webhook → Aggiungi webhook, poi copia l'URL.</p>
      {row("")}
      {groups.map(row)}
    </Section>
  );
}

/** ntfy: alerts of the monitor and of brave mode published by this Mac on the topics of each server. */
function NtfySection() {
  const mon = useMonitor();
  const [topic, setTopic] = useState("");
  const [url, setUrl] = useState<string | null>(null);
  const [boardsTopic, setBoardsTopic] = useState<string | null>(null);
  const n = mon?.settings.ntfy;
  if (!mon || !n) return null;
  const save = (patch: Partial<NtfySettings>) => updateMonitorSettings({ ntfy: { ...n, ...patch } }).catch((e) => notify(toAppError(e).message, "err"));
  const ev = (k: keyof NtfySettings, label: string) => (
    <label className="flex items-center gap-1 text-xs">
      <input type="checkbox" checked={!!n[k]} onChange={(e) => void save({ [k]: e.target.checked })} /> {label}
    </label>
  );
  const test = async () => {
    try {
      await monitorApi.ntfyTest(topic);
      notify(`Inviato su «${topic}»`);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  return (
    <Section title="Notifiche ntfy" icon={Bell} help="multi-cliente#ntfy">
      <Row label="Questo Mac pubblica su ntfy" hint="Gli allarmi vanno sui topic indicati in ogni server. Attivalo su un solo Mac del team, altrimenti arrivano doppi. A Mac spento o in stop non parte nulla">
        <input type="checkbox" className="size-4" checked={n.enabled} onChange={(e) => void save({ enabled: e.target.checked })} />
      </Row>
      <Row label="Server ntfy">
        <input className="field w-72 font-mono text-xs" value={url ?? n.url} onChange={(e) => setUrl(e.target.value)} onBlur={() => url != null && void save({ url: url.trim() }).then(() => setUrl(null))} placeholder="https://ntfy.sh" />
      </Row>
      <Row label="Token di accesso" hint="Token dell'utente ntfy che può pubblicare sui topic (tk_…), salvato nel portachiavi">
        <TokenField kind="ntfy" stored={mon.ntfyToken} placeholder="tk_…" onSaved={(m) => notify(m.text, m.ok ? "ok" : "err")} />
      </Row>
      <Row label="Cosa pubblicare">
        <div className="flex flex-wrap gap-x-3 gap-y-1">
          {ev("problems", "problemi e attenzione")}
          {ev("recovered", "ritorno a posto")}
          {ev("disk", "disco in esaurimento")}
          {ev("brave", "modalità brave")}
          {ev("maintenance", "inizio e fine manutenzione")}
        </div>
      </Row>
      <Row label="Topic degli avvisi delle dashboard" hint="Gli avvisi dei box delle dashboard personali («Avvisa se…») non hanno un server: vanno su questo topic (vuoto: solo notifica del Mac e Google Chat)">
        <input className="field w-48 font-mono text-xs" value={boardsTopic ?? n.boardsTopic ?? ""} placeholder="topic" onChange={(e) => setBoardsTopic(e.target.value)} onBlur={() => boardsTopic != null && void save({ boardsTopic: boardsTopic.trim() }).then(() => setBoardsTopic(null))} />
      </Row>
      <Row label="Prova" hint="Manda un messaggio di prova su un topic, anche se questo Mac non pubblica ancora">
        <input className="field w-48 font-mono text-xs" value={topic} placeholder="topic" onChange={(e) => setTopic(e.target.value)} />
        <button className="btn" disabled={!topic.trim()} onClick={() => void test()}>
          Invia prova
        </button>
      </Row>
    </Section>
  );
}

/** One line on the NetBird client of this Mac. */
function LocalClientState({ s }: { s: LocalStatus }) {
  if (!s.found) return <span className="text-zinc-500">comando netbird non trovato</span>;
  if (s.problem)
    return (
      <span className="text-red-600" title={s.error || s.managementError || undefined}>
        {s.problem.replace(/^il client NetBird di questo Mac /, "")}
      </span>
    );
  return (
    <span>
      <span className="text-emerald-600">connesso</span>
      {s.ip ? ` · ${s.ip}` : ""}
      {s.peersTotal ? ` · ${s.peersConnected}/${s.peersTotal} peer collegati` : ""}
      {s.version ? ` · versione ${s.version}` : ""}
    </span>
  );
}

/** NetBird: this Mac's client and peer status from the management API, to tell a server off the network from a problem here. */
function NetbirdSection() {
  const mon = useMonitor();
  const [url, setUrl] = useState<string | null>(null);
  const [local, setLocal] = useState<LocalStatus | null>(null);
  const readLocal = () =>
    monitorApi
      .netbirdLocal()
      .then(setLocal)
      .catch((e) => notify(toAppError(e).message, "err"));
  useEffect(() => {
    void readLocal();
  }, []);
  const nb = mon?.settings.netbird;
  if (!mon || !nb) return null;
  const save = (patch: Partial<typeof nb>) => updateMonitorSettings({ netbird: { ...nb, ...patch } }).catch((e) => notify(toAppError(e).message, "err"));
  const test = async () => {
    try {
      const peers = await monitorApi.netbirdPeers();
      if (!peers) return notify("Attiva NetBird e salva il token", "warn");
      const on = peers.filter((p) => p.connected).length;
      notify(`${peers.length} peer, ${on} connessi`);
    } catch (e) {
      notify(toAppError(e).message, "err");
    }
  };
  return (
    <Section title="NetBird" icon={Network} help="multi-cliente#netbird">
      <Row label="Project di questo Mac" hint="Letto da «netbird status»: se è spento o chiede il login, la dashboard e gli errori di connessione lo dicono">
        <span className="text-xs">{local ? <LocalClientState s={local} /> : "…"}</span>
        <button className="btn" onClick={() => void readLocal()}>
          Aggiorna
        </button>
      </Row>
      <Row label="Usa l'API di NetBird" hint="Quando un server non risponde, Skipper guarda se il suo peer è connesso: «offline su NetBird» oppure un problema da questa parte">
        <input type="checkbox" className="size-4" checked={nb.enabled} onChange={(e) => void save({ enabled: e.target.checked })} />
      </Row>
      <Row label="Indirizzo dell'API" hint="https://api.netbird.io, oppure quello del vostro management">
        <input className="field w-72 font-mono text-xs" value={url ?? nb.url} onChange={(e) => setUrl(e.target.value)} onBlur={() => url != null && void save({ url: url.trim() || "https://api.netbird.io" }).then(() => setUrl(null))} />
      </Row>
      <Row label="Token personale" hint="Personal access token di NetBird (basta un utente in sola lettura), salvato nel portachiavi">
        <TokenField kind="netbird" stored={mon.netbirdToken} placeholder="nbp_…" onSaved={(m) => notify(m.text, m.ok ? "ok" : "err")} />
        <button className="btn" onClick={() => void test()}>
          Prova
        </button>
      </Row>
    </Section>
  );
}
