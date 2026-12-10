/**
 * Branch graph of the History (lanes, dots and lines, like the git clients). Commits come in
 * `git log --date-order`: a commit always after its children. Each row is drawn in three
 * heights: the top edge, the dot (centre) and the bottom edge.
 */

export interface GraphLine {
  /** Column at the start (top edge, or the dot for the lower half). */
  from: number;
  /** Column at the end (the dot for the upper half, or the bottom edge). */
  to: number;
  color: number;
}

export interface GraphRow {
  /** Column of the dot. */
  col: number;
  color: number;
  /** Top edge → centre. */
  up: GraphLine[];
  /** Centre → bottom edge. */
  down: GraphLine[];
  /** Columns used by the row. */
  width: number;
}

export const GRAPH_COLORS = ["#0ea5e9", "#f97316", "#22c55e", "#a855f7", "#ef4444", "#eab308", "#14b8a6", "#ec4899"];

export function layout(commits: { hash: string; parents: string[] }[]): GraphRow[] {
  /** Hash expected in each column (null = free). */
  const lanes: (string | null)[] = [];
  const colors: number[] = [];
  let next = 0;
  const free = () => {
    const i = lanes.indexOf(null);
    return i < 0 ? lanes.length : i;
  };
  const rows: GraphRow[] = [];
  for (const c of commits) {
    let col = lanes.indexOf(c.hash);
    const fresh = col < 0;
    if (fresh) {
      col = free();
      lanes[col] = c.hash;
      colors[col] = next++ % GRAPH_COLORS.length;
    }
    const before = lanes.length;
    const up: GraphLine[] = [];
    lanes.forEach((h, i) => {
      if (h === null || (i === col && fresh)) return;
      up.push({ from: i, to: h === c.hash ? col : i, color: colors[i] });
    });
    const color = colors[col];
    // Other columns waiting for this commit end here (branches that started from it).
    lanes.forEach((h, i) => {
      if (h === c.hash && i !== col) lanes[i] = null;
    });
    const down: GraphLine[] = [];
    /** Columns that pass through this row (not this commit's). */
    const through = lanes.map((h, i) => (h !== null && i !== col ? i : -1)).filter((i) => i >= 0);
    /** A column passing through that moves to another one (two columns waiting for the same parent). */
    const moved = new Map<number, number>();
    const [first, ...others] = c.parents;
    if (!first) lanes[col] = null;
    else {
      const there = lanes.findIndex((h, i) => h === first && i !== col);
      if (there >= 0 && there < col) {
        // The first parent is already expected on the left: this column joins it.
        lanes[col] = null;
        down.push({ from: col, to: there, color: colors[there] });
      } else {
        lanes[col] = first;
        down.push({ from: col, to: col, color });
        if (there >= 0) {
          // Expected on the right too: that column comes here (the leftmost one goes on).
          lanes[there] = null;
          moved.set(there, col);
        }
      }
    }
    for (const i of through) down.push({ from: i, to: moved.get(i) ?? i, color: colors[i] });
    for (const p of others) {
      let i = lanes.indexOf(p);
      if (i < 0) {
        i = free();
        lanes[i] = p;
        colors[i] = next++ % GRAPH_COLORS.length;
      }
      down.push({ from: col, to: i, color: colors[i] });
    }
    while (lanes.length && lanes[lanes.length - 1] === null) lanes.pop();
    rows.push({ col, color, up, down, width: Math.max(before, lanes.length, col + 1) });
  }
  return rows;
}

/** Commits reachable from `from` (hashes), following the parents among the loaded ones. */
export function reachable(commits: { hash: string; parents: string[] }[], from: string): Set<string> {
  const byHash = new Map(commits.map((c) => [c.hash, c]));
  const seen = new Set<string>();
  const stack = [from];
  while (stack.length) {
    const h = stack.pop()!;
    if (seen.has(h)) continue;
    seen.add(h);
    for (const p of byHash.get(h)?.parents ?? []) stack.push(p);
  }
  return seen;
}
