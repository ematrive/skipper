/**
 * Is something running in a terminal? Guessed from its output, so it works for anything
 * (a build, a deploy, Claude Code at work, inside tmux too) with nothing set up on the server:
 * output going on for BUSY_MS = busy; no output for QUIET_MS after a busy stretch = done.
 * Output right after a key press is the echo of typing and does not count; a lone burst (tmux
 * redrawing its clock) is too short to become busy.
 *
 * A program that says it is working (Claude Code: a turning glyph at the start of the window
 * title, «◐ …» → «✳ …» when it stops; OSC 9;4 progress) overrides the guess: `noteProgram`.
 */
export const BUSY_MS = 2000;
export const QUIET_MS = 1500;
export const ECHO_MS = 400;

export interface Activity {
  /** Start of the current stretch of output (null: quiet). */
  start: number | null;
  last: number;
  busy: boolean;
  lastKey: number;
  /** Length of the busy stretch that just ended (set when tick / noteProgram return "done"). */
  ran: number;
  /** What the program itself says: working since `programStart`, waiting, or nothing said. */
  program: "busy" | "idle" | null;
  programStart: number;
}

export const createActivity = (): Activity => ({ start: null, last: 0, busy: false, lastKey: -Infinity, ran: 0, program: null, programStart: 0 });

export function noteKey(a: Activity, now: number) {
  a.lastKey = now;
}

/** Output arrived; true when the terminal just became busy. */
export function noteOutput(a: Activity, now: number): boolean {
  if (a.program === "busy") return false;
  if (now - a.lastKey < ECHO_MS) return false;
  if (a.start === null || now - a.last > QUIET_MS) a.start = now;
  a.last = now;
  if (!a.busy && now - a.start >= BUSY_MS) return (a.busy = true);
  return false;
}

/** Called regularly: "done" when a busy stretch just ended, "quiet" when a short one did. */
export function tick(a: Activity, now: number): "done" | "quiet" | null {
  if (a.program === "busy") return null;
  if (a.start === null || now - a.last <= QUIET_MS) return null;
  const was = a.busy;
  a.ran = was ? a.last - a.start : 0;
  a.start = null;
  a.busy = false;
  return was ? "done" : "quiet";
}

/**
 * The program said it is working ("busy"), waiting for you ("idle"), or nothing (null: a title
 * of the shell, the program ended): "busy" when it just started, "done" when a working stretch
 * just ended (`ran` set; the guess from the output starts again from quiet).
 */
export function noteProgram(a: Activity, state: "busy" | "idle" | null, now: number): "busy" | "done" | null {
  const was = a.program;
  a.program = state;
  if (state === "busy") {
    if (was === "busy") return null;
    a.programStart = now;
    a.start = null;
    a.busy = false;
    return "busy";
  }
  if (was !== "busy") return null;
  a.ran = now - a.programStart;
  a.start = null;
  a.busy = false;
  return "done";
}

/** Turning glyphs of a working program at the start of the title (Claude Code: ◐◑◒◓; braille spinners). */
const SPIN = /^[\u25d0-\u25d3\u2801-\u28ff]/u;
/** Claude Code waiting for you. */
const WAITING = /^\u2733/u;

/**
 * Window title of a terminal (OSC 0/2). In the tmux sessions of Skipper it comes from tmux
 * (`set-titles-string` in term.rs) as «tmux:<session>:<title of the pane>»: the session's name
 * (it follows `rename-session`) and the title the program inside set. tmux session names
 * never contain «:», so the first one splits them.
 */
export function parseTitle(raw: string, inTmux: boolean): { session?: string; title: string; state: "busy" | "idle" | null } {
  let title = raw;
  let session: string | undefined;
  const m = inTmux ? /^tmux:([^:]*):([\s\S]*)$/.exec(raw) : null;
  if (m) {
    session = m[1];
    title = m[2];
  }
  const t = title.trimStart();
  return { session, title, state: SPIN.test(t) ? "busy" : WAITING.test(t) ? "idle" : null };
}
