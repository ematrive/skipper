/** SSH terminals and quick commands (backend: src-tauri/src/term.rs). */
import { windowSuffix } from "../../lib/window";
import { Channel, invoke } from "@tauri-apps/api/core";

export type TermEvent = { type: "data"; b64: string } | { type: "exit"; code: number | null } | { type: "closed"; reason: string; requested?: boolean };

export interface TmuxSession {
  name: string;
  windows: number;
  /** Clients attached right now. */
  attached: number;
  /** Unix seconds. */
  activity: number;
}

export interface TmuxWindow {
  index: number;
  name: string;
  active: boolean;
  panes: number;
}

/** What can be asked to a tmux session (TmuxAction in term.rs). */
export type TmuxAction =
  | { kind: "selectWindow"; index: number }
  | { kind: "newWindow" }
  | { kind: "renameWindow"; index: number; name: string }
  | { kind: "killWindow"; index: number }
  | { kind: "split"; vertical: boolean }
  | { kind: "zoom" }
  | { kind: "detachOthers"; pid: number }
  | { kind: "renameSession"; name: string };

export interface QuickCommand {
  id: string;
  /** null = every connection. */
  connId: string | null;
  name: string;
  command: string;
  updatedAt?: string;
}

export const termApi = {
  /** `tmux`: attach to (or create) that tmux session instead of a plain login shell. */
  /** `tmuxMouse`: «mouse on» in Skipper's tmux sessions (Impostazioni → Terminale). */
  open: (connId: string, termId: string, cols: number, rows: number, cwd: string | undefined, tmux: string | undefined, tmuxMouse: boolean, onEvent: (e: TermEvent) => void) => {
    const channel = new Channel<TermEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("term_open", { connId, termId, cols, rows, cwd, tmux, tmuxMouse, channel });
  },
  write: (termId: string, data: string) => invoke<void>("term_write", { termId, data }),
  resize: (termId: string, cols: number, rows: number) => invoke<void>("term_resize", { termId, cols, rows }),
  close: (termId: string) => invoke<void>("term_close", { termId }),
  /** path = start recording (append), null = stop. */
  record: (termId: string, path: string | null, header?: string) => invoke<void>("term_record", { termId, path, header }),
  cwd: (connId: string, pid: number, tmux?: string) => invoke<string>("term_cwd", { connId, pid, tmux }),
  tmuxSessions: (connId: string) => invoke<{ installed: boolean; sessions: TmuxSession[] }>("tmux_sessions", { connId }),
  tmuxKill: (connId: string, name: string) => invoke<void>("tmux_kill", { connId, name }),
  /** New session named by the user (set up like Skipper's own); fails if it exists already. */
  tmuxNew: (connId: string, name: string) => invoke<void>("tmux_new", { connId, name }),
  tmuxWindows: (connId: string, session: string) => invoke<TmuxWindow[]>("tmux_windows", { connId, session }),
  tmuxAction: (connId: string, session: string, action: TmuxAction) => invoke<void>("tmux_action", { connId, session, action }),
  quickList: (connId: string | null) => invoke<QuickCommand[]>("quick_list", { connId }),
  quickUpsert: (command: QuickCommand) => invoke<QuickCommand>("quick_upsert", { command }),
  quickDelete: (id: string) => invoke<void>("quick_delete", { id }),
};

/** Decodes base64 output into bytes for xterm. */
export function b64bytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** `{app}` → the connection's Laravel path (or "." when not set); `{app:nome}` → the server's app with that name (left as is when unknown). */
export const expandCommand = (cmd: string, appPath?: string | null, apps: { name: string; path: string }[] = []) =>
  cmd
    .split("{app}")
    .join(appPath?.replace(/\/+$/, "") || ".")
    .replace(/\{app:([^}]*)\}/g, (m, n: string) => apps.find((a) => a.name.toLowerCase() === n.trim().toLowerCase())?.path ?? m);

/** Examples offered in «Gestisci comandi». */
export const QUICK_EXAMPLES: { name: string; command: string }[] = [
  { name: "Log Laravel in diretta", command: "tail -n 200 -f {app}/storage/logs/laravel.log" },
  { name: "Riavvia le code Laravel", command: "php {app}/artisan queue:restart" },
  { name: "Job falliti", command: "php {app}/artisan queue:failed" },
  { name: "Spazio su disco", command: "df -h" },
  { name: "Memoria", command: "free -m" },
  { name: "Servizi SinLog", command: "systemctl status 'sinlog-*' --no-pager" },
  { name: "Processi più pesanti", command: "top -b -n 1 | head -20" },
];

/** A session name Skipper accepts from the user (valid_tmux_name in term.rs). */
export const validTmuxName = (n: string) => /^[A-Za-z0-9_-]{1,80}$/.test(n);

/**
 * tmux session name for a terminal tab: prefix + this Mac's id (colleagues with the same SSH
 * user don't end up in each other's sessions) + server + number. Letters, digits, - and _ only.
 */
export function tmuxName(serverName: string, n: number): string {
  const slug = serverName.normalize("NFD").replace(/[^A-Za-z0-9]+/g, "-").replace(/^-|-$/g, "").toLowerCase().slice(0, 24) || "server";
  // Another window (⌘⇧N) counts its own free names: «-w<its id>» keeps them apart from the main
  // window's, and the same window reopened at startup finds its sessions again.
  const w = windowSuffix();
  return `skipper-${installId()}-${slug}-${n}${w ? `-w${w}` : ""}`;
}
/** A session Skipper made (is_skipper_session in term.rs); `connector-…` are those made before the rename. */
export const isSkipperSession = (n: string) => n.startsWith("skipper-") || n.startsWith("connector-");
function installId(): string {
  try {
    let id = localStorage.getItem("connector:installId");
    if (!id) localStorage.setItem("connector:installId", (id = Math.random().toString(36).slice(2, 6)));
    return id;
  } catch {
    return "mac";
  }
}

/**
 * `cedit FILE…` (opens files in Skipper's editor). Skipper defines it by itself in the bash
 * shells it opens; this copy is for ~/.bashrc / ~/.zshrc (zsh, tmux servers started elsewhere).
 * Same text as CEDIT_FN in src-tauri/src/term.rs.
 */
export const CEDIT_FN = "cedit(){ [ $# -gt 0 ] || { echo 'uso: cedit FILE...  (apre i file nell editor di Skipper)' >&2; return 1; }; for f in \"$@\"; do p=$(readlink -f -- \"$f\" 2>/dev/null) || p=; [ -n \"$p\" ] || case $f in /*) p=$f;; *) p=$PWD/$f;; esac; if [ -n \"$TMUX\" ]; then printf '\u001bPtmux;\u001b\u001b]1337;ConnectorEdit=%s\u0007\u001b\\' \"$p\"; else printf '\u001b]1337;ConnectorEdit=%s\u0007' \"$p\"; fi; echo \"-> apro $p in Skipper\" >&2; done; }";

/** Connections whose production terminal was already confirmed in this app session. */
export const prodConfirmed = new Set<string>();
