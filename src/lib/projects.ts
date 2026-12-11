/**
 * «Multitasking» (personal option, Impostazioni → Multitasking; «Progetti» while it was being developed): types and pure logic of the projects being
 * developed (a customer's, a library such as the core), shared by the page and the tests. No dependencies
 * (scripts/tests imports it); the Tauri calls are in features/projects/projectsApi.ts
 * (src-tauri/src/projects.rs).
 */

export interface Project {
  id: string;
  name: string;
  /** What it is, shown as a label: one of `KINDS` ("" = not said). */
  kind: string;
  /** The project's folder on the development server, e.g. ~/projects/sinlog-v4/sinlog-acme. */
  devPath: string;
  /** The project's servers (ids). */
  servers: string[];
  /** Marked as being worked on: first among the projects. */
  active: boolean;
  /** Unix seconds: when the work was last opened. */
  openedAt: number;
  notes: string;
}

/** The kinds of project, with their label. The Sinlog core is a library like the others («core», a kind of its own at first, is read as «libreria» by the backend). */
export const KINDS: { id: string; label: string }[] = [
  { id: "cliente", label: "Cliente" },
  { id: "libreria", label: "Libreria" },
  { id: "interno", label: "Interno" },
];
export const kindLabel = (k: string) => KINDS.find((x) => x.id === k)?.label ?? "";

export interface Pane {
  session: string;
  attached: number;
  activity: number;
  pid: number;
  path: string;
  command: string;
}

export interface ClaudeProc {
  pid: number;
  elapsed: number;
  cwd: string;
  session: string | null;
  lastActivity: number | null;
  /** CPU ticks used during the reading (about three seconds): some while it works, none while it waits. */
  cpu?: number | null;
  /** A background session of Claude Code (run by its daemon), in no terminal. */
  background?: boolean;
  /** The short id of a background session (`claude attach <id>`, `claude stop <id>`). */
  job?: string | null;
  /** The name Claude Code gave the session. */
  name?: string | null;
}

export interface RepoState {
  path: string;
  abs: string;
  exists: boolean;
  branch: string | null;
  changes: number;
}

export interface DevStatus {
  now: number;
  tmux: boolean;
  panes: Pane[];
  claude: ClaudeProc[];
  repos: RepoState[];
}

/** A tmux session of the development server, with what runs in it. */
export interface Session {
  name: string;
  attached: boolean;
  activity: number;
  /** Folders of its panes. */
  paths: string[];
  claude: ClaudeProc[];
}

export const emptyProject = (): Project => ({ id: "", name: "", kind: "cliente", devPath: "", servers: [], active: false, openedAt: 0, notes: "" });

/** «Acme Guarnizioni» → «acme-guarnizioni»: letters, digits and dashes (valid in a tmux name). */
export function slug(name: string): string {
  return (
    name
      .normalize("NFD")
      .replace(/[̀-ͯ]/g, "")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 40) || "progetto"
  );
}

/** The tmux session of a project's terminal on the development server. */
export const projectTmux = (c: Pick<Project, "name">) => `progetto-${slug(c.name)}`;
/** Its name before «Clienti» became «Progetti»: such a session is still the project's. */
const oldTmux = (c: Pick<Project, "name">) => `cliente-${slug(c.name)}`;

/** What a pane at its prompt runs (tmux `pane_current_command`). */
const SHELLS = new Set(["bash", "zsh", "fish", "sh", "dash", "ksh"]);

/**
 * Whether `claude` is to be typed when the terminal of a project opens on tmux session `name`:
 * the session is not there yet (it is created at the shell's prompt), or it is there with no
 * Claude Code and every pane at the prompt of its shell. Never into a pane running something else
 * (an editor, a command), and never while the state of the server is not known.
 */
export function wantsClaude(name: string, st: DevStatus | null): boolean {
  if (!st) return false;
  const panes = st.panes.filter((p) => p.session === name);
  if (st.claude.some((x) => x.session === name)) return false;
  return panes.every((p) => SHELLS.has(p.command.replace(/^-/, "")));
}

/** The panes grouped by tmux session, with the Claude Code running in each. */
export function sessionsOf(st: DevStatus | null): Session[] {
  if (!st) return [];
  const by = new Map<string, Session>();
  for (const p of st.panes) {
    const s = by.get(p.session) ?? { name: p.session, attached: false, activity: 0, paths: [], claude: [] };
    s.attached ||= p.attached > 0;
    s.activity = Math.max(s.activity, p.activity);
    if (p.path && !s.paths.includes(p.path)) s.paths.push(p.path);
    by.set(p.session, s);
  }
  for (const c of st.claude) if (c.session && by.has(c.session)) by.get(c.session)!.claude.push(c);
  return [...by.values()].sort((a, b) => b.activity - a.activity);
}

/** `child` is `dir` or inside it. */
export const inside = (child: string, dir: string) => !!dir && (child === dir || child.startsWith(dir.endsWith("/") ? dir : `${dir}/`));

/** The absolute folder of a project on the development server, as last read (null if unknown). */
export function absOf(c: Project, st: DevStatus | null): string | null {
  const r = st?.repos.find((x) => x.path === c.devPath);
  return r?.exists ? r.abs : null;
}

/**
 * Whose session it is: its name is the project's, or all its panes work in the project's folder.
 * A session with windows in several folders (one «sinlog» for many projects) is nobody's: closing
 * a project's sessions must never propose to close the others' too.
 */
export function projectOfSession(s: Session, projects: Project[], st: DevStatus | null): Project | null {
  const byName = projects.find((c) => projectTmux(c) === s.name || oldTmux(c) === s.name);
  if (byName) return byName;
  if (!s.paths.length) return null;
  for (const c of projects) {
    const abs = absOf(c, st);
    if (abs && s.paths.every((p) => inside(p, abs)) && s.claude.every((x) => inside(x.cwd, abs))) return c;
  }
  return null;
}

/** The project's tmux sessions, and the Claude Code working in its folder (also outside tmux or in a session shared with others). */
export function workOf(c: Project, projects: Project[], st: DevStatus | null): { sessions: Session[]; claude: ClaudeProc[] } {
  const sessions = sessionsOf(st).filter((s) => projectOfSession(s, projects, st)?.id === c.id);
  const abs = absOf(c, st);
  const names = new Set(sessions.map((s) => s.name));
  const claude = (st?.claude ?? []).filter((x) => (x.session && names.has(x.session)) || (abs && inside(x.cwd, abs)));
  return { sessions, claude };
}

/** The sessions that are no project's (shown after the projects, so none stays open unnoticed). */
export function orphanSessions(projects: Project[], st: DevStatus | null): Session[] {
  return sessionsOf(st).filter((s) => !projectOfSession(s, projects, st));
}

/**
 * The order of the cards: first those with something open (Claude Code at work, then other
 * sessions or Claude Code), then those marked as being worked on, then the others; by name within.
 */
export function cardOrder(projects: Project[], st: DevStatus | null, now: number): Project[] {
  const rank = (c: Project) => {
    const w = workOf(c, projects, st);
    if (w.claude.some((x) => claudeState(x, now).busy)) return 0;
    if (w.sessions.length || w.claude.length) return 1;
    return c.active ? 2 : 3;
  };
  return [...projects].map((c) => [rank(c), c] as const).sort((a, b) => a[0] - b[0] || a[1].name.localeCompare(b[1].name)).map(([, c]) => c);
}

/** Claude Code idle for a while: probably finished, or waiting for an answer. */
export const IDLE_S = 5 * 60;

/** CPU ticks in a reading from which a Claude Code is at work (measured on the development server: at work 2–4 a second, waiting none). */
export const BUSY_TICKS = 3;

/**
 * «al lavoro» / «fermo da 12 min» for a Claude Code process: at work if it is using the CPU, or
 * if it wrote to its conversation in the last 45 seconds (a minute and a half when the CPU could
 * not be read). A command of several
 * minutes writes nothing meanwhile, but Claude Code keeps running.
 */
export function claudeState(x: ClaudeProc, now: number): { busy: boolean; label: string } {
  if ((x.cpu ?? 0) >= BUSY_TICKS) return { busy: true, label: "al lavoro" };
  if (x.lastActivity == null) return { busy: false, label: `aperto da ${ago(x.elapsed)}` };
  const idle = Math.max(0, now - x.lastActivity);
  // With the CPU read, the last write only covers the moment between two steps: once it has
  // finished, «al lavoro» must not last another minute and a half.
  return idle < (x.cpu == null ? 90 : 45) ? { busy: true, label: "al lavoro" } : { busy: false, label: `fermo da ${ago(idle)}` };
}

/** 75 → «1 min», 7200 → «2 h», 200000 → «2 g». */
export function ago(s: number): string {
  if (s < 60) return `${Math.max(0, Math.round(s))} s`;
  if (s < 3600) return `${Math.round(s / 60)} min`;
  if (s < 86400) return `${Math.round(s / 3600)} h`;
  return `${Math.round(s / 86400)} g`;
}

/** Servers to suggest for a project: those whose name contains its name (or its slug). */
export function suggestServers<T extends { id: string; name: string }>(name: string, servers: T[]): T[] {
  const n = name.trim().toLowerCase();
  const s = slug(name);
  if (n.length < 2) return [];
  return servers.filter((x) => {
    const l = x.name.toLowerCase();
    return l.includes(n) || (s.length >= 2 && slug(x.name).split("-").includes(s));
  });
}

/** Folders to suggest for a project among the repositories of the development server. */
export function suggestFolders(name: string, repos: string[]): string[] {
  const s = slug(name);
  if (s.length < 2) return [];
  return repos.filter((r) => {
    const last = r.split("/").pop() ?? "";
    return last === s || last.endsWith(`-${s}`) || last.startsWith(`${s}-`);
  });
}
