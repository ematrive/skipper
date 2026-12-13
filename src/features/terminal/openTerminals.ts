/**
 * The terminals open in this window, for «Accesso da Claude Code» («cosa dice l'errore nel mio
 * terminale?»): server, tab title and the last lines of screen and scrollback. Only read: Claude
 * Code never writes here (its commands are typed in a new tab by `type_command`).
 */
import { notify } from "../../lib/notify";
import { sessionKey } from "../../lib/session";
import { clipboardWrite, type TerminalApi } from "./TerminalPane";

/** Terminal tabs reopened when the Terminal of this server is opened again (names and folders). */
export const TERM_TABS_KEY = (id: string) => sessionKey(`connector:session:term:${id}`);

/** «Chiudi tutto» on a server: its Terminale starts empty next time instead of reopening the tabs. */
export function forgetTerminalTabs(id: string) {
  try {
    localStorage.removeItem(TERM_TABS_KEY(id));
  } catch {
    /* not persisted */
  }
}

interface OpenTerminal {
  /** Server name, or «Questo Mac». */
  server: string;
  production: boolean;
  title: () => string;
  api: TerminalApi;
  /** A terminal of Questo Mac (the only ones Claude Code sessions of the Mac can run in). */
  local?: boolean;
  /** The tmux session of the tab, if any. */
  tmux?: () => string | undefined;
}

const open = new Map<string, OpenTerminal>();

export function registerTerminal(id: string, t: OpenTerminal | null) {
  if (t) open.set(id, t);
  else open.delete(id);
}

export function terminalsList() {
  return [...open.entries()].map(([id, t]) => ({ id, server: t.server, production: t.production, title: t.title(), alive: t.api.alive() }));
}

/** The last `lines` lines (at most 500), or null when that terminal is not open. */
export function terminalRead(id: string, lines: number): string | null {
  const t = open.get(id);
  return t ? t.api.lastLines(Math.max(1, Math.min(500, Math.floor(lines) || 100))) : null;
}

/**
 * The tab of Questo Mac where a Claude Code session runs (see `features/home/claudeSessions.ts`):
 * by its tmux session, or by the tab's shell among the session's process ancestors.
 */
export function terminalOfSession(pids: number[], tmux: string | null): string | null {
  for (const [id, t] of open) {
    if (!t.local) continue;
    const name = t.tmux?.();
    if (tmux && name) {
      if (name === tmux) return id;
      continue;
    }
    const pid = t.api.pid();
    if (!tmux && pid && pids.includes(pid)) return id;
  }
  return null;
}

/** The terminal API of an open tab (for «Prompt»: pasting into a Claude Code of Questo Mac). */
export const terminalApi = (id: string): TerminalApi | null => open.get(id)?.api ?? null;

/**
 * Pastes a prompt into a terminal only as a bracketed paste: without it xterm sends each newline as
 * Enter and the first line would be submitted. Claude Code asks for it; a tab just attached to tmux
 * gets it from tmux, so this waits up to 5 s. Otherwise the prompt goes to the clipboard.
 */
export async function pasteWhenReady(api: () => TerminalApi | null | undefined, text: string): Promise<boolean> {
  const ready = () => {
    const a = api();
    return a?.alive() && a.bracketedPaste() ? a : null;
  };
  const until = Date.now() + 5000;
  while (!ready() && Date.now() < until) await new Promise((r) => setTimeout(r, 100));
  const a = ready();
  if (a) {
    a.paste(text);
    notify("Prompt incollato in Claude Code: rileggilo e premi Invio");
    return true;
  }
  await clipboardWrite(text).catch(() => {});
  notify("Il terminale non ha attivo l'incolla protetto, e le righe partirebbero una alla volta: non incollo, il prompt è negli appunti", "warn", { ms: 8000 });
  return false;
}
