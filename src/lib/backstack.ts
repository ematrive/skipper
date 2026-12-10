/**
 * «Indietro» of the whole app: the screens shown (a tool, or a server on one of its sections) as
 * opaque keys, for this session only. Pure (no React): the shell feeds it the current key and
 * restores the one `back` returns.
 */

/** Changes closer than this to the previous one are one navigation (select → section, redirects). */
export const CHAIN_MS = 400;
/** A return not reached within this time (the target redirected elsewhere) stops waiting. */
export const PENDING_MS = 1000;
export const MAX_ENTRIES = 100;

export interface Snapshot {
  /** Screens to go back to, oldest first. */
  stack: readonly string[];
  /** Last screen recorded (a form is not recorded: this stays the screen under it). */
  current: string | null;
}

export function createBackstack() {
  let stack: string[] = [];
  let current: string | null = null;
  let since = -Infinity;
  let pending: { key: string; at: number } | null = null;
  let snap: Snapshot = { stack, current };
  const listeners = new Set<() => void>();
  const changed = () => {
    snap = { stack, current };
    listeners.forEach((l) => l());
  };

  return {
    /** The screen `key` is now shown, at time `at` (ms). */
    visit(key: string, at: number) {
      if (pending && at - pending.at > PENDING_MS) pending = null;
      if (key === current) {
        if (pending?.key === key) pending = null;
        return;
      }
      if (pending) {
        // On the way to the target: intermediate screens are not new steps.
        if (pending.key === key) pending = null;
        current = key;
        since = at;
        return changed();
      }
      if (current !== null && at - since >= CHAIN_MS && stack[stack.length - 1] !== current) stack = [...stack, current].slice(-MAX_ENTRIES);
      current = key;
      since = at;
      changed();
    },
    /**
     * The screen to show for «Indietro», or null. `here`: the key of what is shown now (null on a
     * form, whose way back is the screen under it). `valid`: false for screens no longer there.
     */
    back(here: string | null, valid: (key: string) => boolean, at: number): string | null {
      if (here === null && current !== null && valid(current)) {
        pending = { key: current, at };
        return current;
      }
      const s = [...stack];
      while (s.length) {
        const key = s.pop()!;
        if (key === current || !valid(key)) continue;
        stack = s;
        pending = { key, at };
        current = key;
        since = at;
        changed();
        return key;
      }
      if (s.length !== stack.length) {
        stack = s;
        changed();
      }
      return null;
    },
    /** Whether «Indietro» has somewhere to go (`here` as in `back`). */
    canBack: (s: Snapshot, here: string | null) => s.stack.length > 0 || (here === null && s.current !== null),
    snapshot: () => snap,
    subscribe(l: () => void) {
      listeners.add(l);
      return () => void listeners.delete(l);
    },
  };
}

export type Backstack = ReturnType<typeof createBackstack>;
