/**
 * Thresholds as warning / problem, the same as src-tauri/src/sinlog/health.rs (which judges the dashboard and the
 * notifications): Host, Questo Mac and the dashboard charts use these. scripts/tests/thresholds.test.ts compares them.
 */
export const LIMITS = {
  /** Fullest disk, used %: above. */
  diskPct: { warn: 85, bad: 90 },
  /** Load average (1 min) per CPU: above. */
  loadPerCpu: { warn: 1, bad: 2 },
  /** Available memory %: below. */
  memFreePct: { warn: 15, bad: 5 },
  /** Days before the HTTPS certificate expires: below. */
  certDays: { warn: 21, bad: 7 },
  /** Redis used memory over maxmemory, %: above. */
  redisMemPct: { warn: 80, bad: 90 },
} as const;

export type Limit = { warn: number; bad: number };
export type LimitLevel = "warn" | "bad" | undefined;

/** Level of a value where higher is worse (disk, load). */
export const above = (v: number, l: Limit): LimitLevel => (v > l.bad ? "bad" : v > l.warn ? "warn" : undefined);
/** Level of a value where lower is worse (free memory, certificate days). */
export const below = (v: number, l: Limit): LimitLevel => (v < l.bad ? "bad" : v < l.warn ? "warn" : undefined);

/** Available memory % computed as the backend does (rounded down), so Host and the dashboard agree at the edges. */
export const memFreePct = (available: number, total: number): number => (total ? Math.floor((available * 100) / total) : 100);
