// Tests of the folder tree of Git Changes: node --experimental-strip-types scripts/tests/pathTree.test.ts
import assert from "node:assert/strict";
import { treeDirs, treeRows } from "../../src/lib/pathTree.ts";

const id = (p: string) => p;
const show = (rows: ReturnType<typeof treeRows<string>>) => rows.map((r) => `${"  ".repeat(r.depth)}${r.kind === "dir" ? `[${r.name}] ${r.items.length}` : r.name}`);

// Folders first, then files; a folder with only one folder inside is joined with it.
{
  const rows = treeRows(["README.md", "src/features/git/A.tsx", "src/features/git/B.tsx", "src/lib/x.ts", "a.txt"], id, new Set());
  assert.deepEqual(show(rows), ["[src] 3", "  [features/git] 2", "    A.tsx", "    B.tsx", "  [lib] 1", "    x.ts", "a.txt", "README.md"]);
  const git = rows.find((r) => r.kind === "dir" && r.name === "features/git");
  assert.equal(git?.kind === "dir" && git.path, "src/features/git", "the joined folder keeps the full path");
}

// A whole chain without files becomes one row.
{
  assert.deepEqual(show(treeRows(["a/b/c/d.txt"], id, new Set())), ["[a/b/c] 1", "  d.txt"]);
}

// Closed folders hide their content but keep every item (for the checkbox and the stage).
{
  const rows = treeRows(["src/a.ts", "src/sub/b.ts", "c.ts"], id, new Set(["src"]));
  assert.deepEqual(show(rows), ["[src] 2", "c.ts"]);
  const src = rows[0];
  assert.ok(src.kind === "dir");
  assert.deepEqual(src.items, ["src/a.ts", "src/sub/b.ts"]);
}

// A new folder listed as «dir/» is a leaf, not an empty folder.
{
  assert.deepEqual(show(treeRows(["storage/new/", "storage/x.log"], id, new Set())), ["[storage] 2", "  new/", "  x.log"]);
}

// Items are generic.
{
  const rows = treeRows([{ path: "a/b.ts" }], (f) => f.path, new Set());
  assert.equal(rows[1].kind === "file" && rows[1].item.path, "a/b.ts");
}

assert.deepEqual(treeDirs(["src/features/git/A.tsx", "src/lib/x.ts", "z.ts"], id), ["src", "src/features/git", "src/lib"]);

console.log("pathTree: ok");
