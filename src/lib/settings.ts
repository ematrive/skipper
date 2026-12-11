/**
 * User settings (Impostazioni, ⌘,): appearance, terminal, editor, startup. One JSON object in
 * localStorage (`connector:settings`), best effort; missing keys take the defaults, so new
 * settings need no migration. Theme, zoom, session restore and the automatic count keep their
 * own modules (theme.ts, gestures.ts, session.ts, prefs.ts) and are only shown in the view.
 */
import { useSyncExternalStore } from "react";
import { ACCENTS } from "./accents";
import { setPlainInputs } from "./inputs";
import type { SidebarLayout } from "./sidebarLayout";
import type { ServerListPrefs } from "./serverList";
import { migrateStartup, type StartupLayout, type StartupMode } from "./startupLayout";

export interface Settings {
  /** Spacing scale of the whole interface. */
  density: "compact" | "normal" | "comfortable";
  /** Key of ACCENTS: replaces the azure accent (selection, buttons, links). */
  accent: string;
  uiFont: "system" | "rounded" | "serif" | "mono";
  // Terminal
  termFont: string;
  termFontSize: number;
  /** "auto" follows the app's light/dark theme; otherwise a key of TERM_THEMES. */
  termTheme: string;
  termCursor: "block" | "bar" | "underline";
  termCursorBlink: boolean;
  termScrollback: number;
  /** Wheel/trackpad speed in the terminal (xterm scrollSensitivity: also tmux, Claude Code, less). */
  termScrollSpeed: number;
  termCopyOnSelect: boolean;
  /** GPU renderer (WebGL) in the terminals; off: xterm's DOM renderer. */
  termWebgl: boolean;
  termOptionMeta: boolean;
  /** System notification on bell / OSC 9 / OSC 777 when the terminal is not in front. */
  termNotify: boolean;
  /** Default of «tmux» for servers without their own choice. */
  termTmux: boolean;
  /** Skipper's tmux sessions with «mouse on» (the wheel scrolls; selecting needs Option). */
  termTmuxMouse: boolean;
  /** Per server id: terminals in tmux sessions (local to this Mac, not shared with the team). */
  tmuxServers: Record<string, boolean>;
  /** Reconnect by itself when the connection drops. */
  termAutoReconnect: boolean;
  // Editors
  editorFont: string;
  editorFontSize: number;
  /** Long lines wrapped in the SQL editor. */
  editorWrap: boolean;
  // Startup and behaviour
  /** Left page and right tabs at startup: as at the last exit, the Home, or `startupLayout` (startupLayout.ts). */
  startup: StartupMode;
  /** The arrangement chosen for `startup: "layout"`. */
  startupLayout: StartupLayout | null;
  /** The «what's new» tutorial opens by itself on the first start of a new version. */
  whatsNewTour: boolean;
  /** No automatic capitals, autocorrect or spell-check underline in fields. */
  plainInputs: boolean;
  /** Team: minutes between automatic syncs with the archive (SSH); 0 = only at startup and by hand. */
  teamSyncMin: 2 | 10 | 30 | 0;
  /** New versions of Skipper searched by themselves, at startup and every hour. */
  updateAuto: boolean;
  /** A new version found is downloaded in the background (not opened). */
  updateDownload: boolean;
  /** «Salta questa versione»: not announced again. */
  updateSkipped: string | null;
  /** Analyses of Host (procs, disk, system, services) that start without the box «cosa esegue». */
  hostAnalysisSkip: Record<string, boolean>;
  /** Git repositories of another user allowed to be read («connId|top»): see features/git. */
  gitTrusted: Record<string, boolean>;
  /** Git Changes grouped by folder instead of one flat list. */
  gitChangesTree: boolean;
  /** Order of the tools in a server's bar (File, Terminale, Host…), the same for every server; [] = default. */
  serverToolOrder: string[];
  /** «Fissati» next to «Affianca» (max 5, in this order): ids as `openSplit` takes them (see features/pins). */
  pinned: string[];
  /** Order of the tools and folders at the top of the sidebar (see lib/sidebarLayout); null = default. */
  sidebarLayout: SidebarLayout | null;
  /** The list of servers in the sidebar: order, hidden workspaces, rows, filter (see lib/serverList); null = default. */
  sidebarServers: Partial<ServerListPrefs> | null;
  /** «Multitasking»: the page of the projects being developed, in the sidebar (personal, off by default). */
  projectsView: boolean;
  /** The server where the projects are developed; "" = none chosen. */
  projectsDevServer: string;
  /** Opening a project types `claude` in its terminal, when Claude Code is not already there. */
  projectsClaude: boolean;
  /** «Prompt» of a project: Claude's suggestions when typing stops. */
  promptHints: boolean;
  /** «Prompt»: local checks turned off (ids of lib/promptCheck.ts). */
  promptChecksOff: string[];
  /** «Prompt»: the git state added to the text sent to Claude Code. */
  promptGit: boolean;
  /** «Prompt»: the user's templates for a new prompt (lib/promptTemplates.ts). */
  promptTemplates: { name: string; body: string }[];
  /** «Prompt»: repeated rules not to propose for CLAUDE.md, by project id (normalized lines). */
  promptIgnoredRules: Record<string, string[]>;
  // Assistente (Claude Code of this Mac)
  /** Buttons of the Assistente in Git, SQL, terminal, logs and the palette. */
  aiEnabled: boolean;
  /** "" = Claude Code's own default. */
  aiModel: "sonnet" | "haiku" | "opus" | "";
  /** E-mails, phones, tax codes and IBANs masked in what is sent. */
  aiMask: boolean;
  /** The notice «what is sent where» was accepted. */
  aiConsent: boolean;
  /** The notice of the chat (tools on the servers) was accepted. */
  aiChatConsent: boolean;
}

export const MONO_FONTS: [string, string][] = [
  ["", "Predefinito (SF Mono)"],
  ['"JetBrains Mono"', "JetBrains Mono"],
  ['"Fira Code"', "Fira Code"],
  ['"Cascadia Code"', "Cascadia Code"],
  ["Menlo", "Menlo"],
  ["Monaco", "Monaco"],
  ['"Source Code Pro"', "Source Code Pro"],
  ['"MesloLGS NF"', "MesloLGS NF (Nerd Font)"],
];
const MONO_FALLBACK = 'ui-monospace, "SF Mono", Menlo, Monaco, Consolas, monospace';
/** CSS font-family for a font chosen in Impostazioni (installed on the Mac, else the fallback). */
export const monoStack = (f: string) => (f ? `${f}, ${MONO_FALLBACK}` : MONO_FALLBACK);

export const DEFAULTS: Settings = {
  density: "normal",
  accent: "sky",
  uiFont: "system",
  termFont: "",
  termFontSize: 12,
  termTheme: "auto",
  termCursor: "block",
  termCursorBlink: true,
  termScrollback: 10000,
  termScrollSpeed: 1.5,
  termCopyOnSelect: false,
  termWebgl: true,
  termOptionMeta: true,
  termNotify: true,
  termTmux: false,
  termTmuxMouse: true,
  tmuxServers: {},
  termAutoReconnect: true,
  editorFont: "",
  editorFontSize: 13,
  editorWrap: false,
  startup: "last",
  startupLayout: null,
  whatsNewTour: true,
  plainInputs: true,
  teamSyncMin: 2,
  updateAuto: true,
  updateDownload: true,
  updateSkipped: null,
  hostAnalysisSkip: {},
  gitTrusted: {},
  gitChangesTree: false,
  serverToolOrder: [],
  pinned: [],
  sidebarLayout: null,
  sidebarServers: null,
  projectsView: false,
  projectsDevServer: "",
  projectsClaude: true,
  promptHints: true,
  promptChecksOff: [],
  promptGit: false,
  promptTemplates: [],
  promptIgnoredRules: {},
  aiEnabled: true,
  aiModel: "sonnet",
  aiMask: true,
  aiConsent: false,
  aiChatConsent: false,
};

const KEY = "connector:settings";
const listeners = new Set<() => void>();

function read(): Settings {
  try {
    const v = migrateStartup(JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<Settings>);
    // «Clienti» became «Progetti»: the page stays on, on the same development server.
    const old = v as { clientsView?: boolean; clientsDevServer?: string };
    if (v.projectsView === undefined && old.clientsView !== undefined) v.projectsView = old.clientsView;
    if (v.projectsDevServer === undefined && old.clientsDevServer !== undefined) v.projectsDevServer = old.clientsDevServer;
    return { ...DEFAULTS, ...v };
  } catch {
    return { ...DEFAULTS };
  }
}
let current = read();

export const getSettings = () => current;

export function setSetting<K extends keyof Settings>(k: K, v: Settings[K]) {
  // Read again first: another window (⌘⇧N) may have changed other settings meanwhile.
  current = { ...read(), [k]: v };
  try {
    const diff = Object.fromEntries(Object.entries(current).filter(([key, val]) => JSON.stringify(DEFAULTS[key as keyof Settings]) !== JSON.stringify(val)));
    if (Object.keys(diff).length) localStorage.setItem(KEY, JSON.stringify(diff));
    else localStorage.removeItem(KEY);
  } catch {
    /* not persisted */
  }
  apply();
  listeners.forEach((l) => l());
}

/** Changes made by another window: from the `storage` event, and again when this one comes to the front. */
function syncFromOtherWindows() {
  const next = read();
  if (JSON.stringify(next) === JSON.stringify(current)) return;
  current = next;
  apply();
  listeners.forEach((l) => l());
}
if (typeof window !== "undefined") {
  window.addEventListener("storage", (e) => e.key === KEY && syncFromOtherWindows());
  window.addEventListener("focus", syncFromOtherWindows);
}

export function resetSettings(keys: (keyof Settings)[]) {
  for (const k of keys) setSetting(k, DEFAULTS[k]);
}

export function useSettings(): Settings {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => current,
  );
}

const UI_FONTS: Record<Settings["uiFont"], string> = {
  system: "",
  rounded: 'ui-rounded, "SF Pro Rounded", -apple-system, BlinkMacSystemFont, sans-serif',
  serif: 'ui-serif, "New York", Georgia, serif',
  mono: 'ui-monospace, "SF Mono", Menlo, monospace',
};
const SPACING: Record<Settings["density"], string> = { compact: "0.21rem", normal: "", comfortable: "0.29rem" };

/** Applies the appearance settings as CSS variables on <html> (Tailwind v4 reads them). */
function apply() {
  const s = current;
  const root = document.documentElement.style;
  const set = (name: string, v: string) => (v ? root.setProperty(name, v) : root.removeProperty(name));
  set("--spacing", SPACING[s.density]);
  set("--font-sans", UI_FONTS[s.uiFont]);
  const acc = ACCENTS[s.accent];
  for (const shade of Object.keys(ACCENTS.sky.shades)) set(`--color-sky-${shade}`, s.accent !== "sky" && acc ? acc.shades[shade] : "");
  set("--editor-font", s.editorFont ? monoStack(s.editorFont) : "");
  document.documentElement.classList.toggle("editor-font", !!s.editorFont);
  set("--editor-font-size", s.editorFontSize !== DEFAULTS.editorFontSize ? `${s.editorFontSize}px` : "");
  setPlainInputs(s.plainInputs);
}

if (typeof document !== "undefined") apply();
