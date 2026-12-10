// Tests of the History's branch graph: node --experimental-strip-types scripts/tests/gitGraph.test.ts
import assert from "node:assert/strict";
import { layout, reachable } from "../../src/features/git/graph.ts";

const c = (hash: string, ...parents: string[]) => ({ hash, parents });

// Linear history: one column, lines only between the dots.
{
  const rows = layout([c("c", "b"), c("b", "a"), c("a")]);
  assert.deepEqual(rows.map((r) => r.col), [0, 0, 0]);
  assert.deepEqual(rows[0].up, [], "the first commit has nothing above");
  assert.deepEqual(rows[1].up, [{ from: 0, to: 0, color: 0 }]);
  assert.deepEqual(rows[2].down, [], "the root has nothing below");
  assert.ok(rows.every((r) => r.width === 1));
}

// A branch merged back: m merges f into main; f and b share the parent a.
{
  const rows = layout([c("m", "b", "f"), c("f", "a"), c("b", "a"), c("a")]);
  assert.equal(rows[0].col, 0);
  assert.deepEqual(rows[0].down.map((l) => [l.from, l.to]), [[0, 0], [0, 1]], "merge: one line down, one to the side");
  assert.equal(rows[1].col, 1, "the merged branch in the second column");
  assert.equal(rows[2].col, 0);
  // f's column waits for a, like main: it joins main's column.
  assert.ok(rows[1].down.some((l) => l.from === 1 && l.to === 0) || rows[2].down.some((l) => l.to === 0));
  assert.equal(rows[3].col, 0);
  assert.equal(rows[3].width, 1, "columns closed at the end");
}

// Two branches never merged (All branches): two columns side by side.
{
  const rows = layout([c("x2", "x1"), c("y2", "y1"), c("x1"), c("y1")]);
  assert.deepEqual(rows.map((r) => r.col), [0, 1, 0, 1]);
  assert.notEqual(rows[0].color, rows[1].color);
}

// A freed column is reused (no growing to the right).
{
  const rows = layout([c("t1"), c("s2", "s1"), c("s1")]);
  assert.deepEqual(rows.map((r) => r.col), [0, 0, 0]);
}

// Unpushed commits: reachable from HEAD but not from the upstream.
{
  const list = [c("h2", "h1"), c("h1", "u"), c("u", "o"), c("o")];
  const up = reachable(list, "u");
  const ahead = [...reachable(list, "h2")].filter((h) => !up.has(h));
  assert.deepEqual(ahead.sort(), ["h1", "h2"]);
}

console.log("gitGraph ok");
