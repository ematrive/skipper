/**
 * Paths as a folder tree (Git Changes): folders first, then files, alphabetical; a folder whose
 * only content is one folder is shown joined with it («src/features/git»), as in VS Code.
 * A path ending in «/» (a new folder that git lists as one entry) is a leaf, not a folder.
 */

export type TreeRow<T> =
  | { kind: "dir"; depth: number; /** Full path, without the final «/». */ path: string; name: string; /** Every item under the folder, also in closed subfolders. */ items: T[] }
  | { kind: "file"; depth: number; name: string; item: T };

interface Dir<T> {
  name: string;
  path: string;
  dirs: Map<string, Dir<T>>;
  files: { name: string; item: T }[];
  items: T[];
}

const newDir = <T,>(name: string, path: string): Dir<T> => ({ name, path, dirs: new Map(), files: [], items: [] });
const cmp = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: "base" });

function build<T>(items: T[], pathOf: (t: T) => string): Dir<T> {
  const root = newDir<T>("", "");
  for (const it of items) {
    const p = pathOf(it);
    const isDir = p.endsWith("/");
    const parts = p.replace(/\/+$/, "").split("/").filter(Boolean);
    if (!parts.length) continue;
    let d = root;
    d.items.push(it);
    for (let i = 0; i < parts.length - 1; i++) {
      let c = d.dirs.get(parts[i]);
      if (!c) d.dirs.set(parts[i], (c = newDir<T>(parts[i], parts.slice(0, i + 1).join("/"))));
      c.items.push(it);
      d = c;
    }
    d.files.push({ name: parts[parts.length - 1] + (isDir ? "/" : ""), item: it });
  }
  return root;
}

/** Joins a folder with its only subfolder while it has no files of its own. */
function compact<T>(d: Dir<T>): Dir<T> {
  let cur = d;
  let name = d.name;
  while (cur.files.length === 0 && cur.dirs.size === 1) {
    const only = [...cur.dirs.values()][0];
    name = `${name}/${only.name}`;
    cur = only;
  }
  return cur === d ? d : { ...cur, name };
}

/** Rows to show: closed folders (by path) hide their content. */
export function treeRows<T>(items: T[], pathOf: (t: T) => string, collapsed: ReadonlySet<string>): TreeRow<T>[] {
  const rows: TreeRow<T>[] = [];
  const walk = (d: Dir<T>, depth: number) => {
    for (const sub of [...d.dirs.values()].map(compact).sort((a, b) => cmp(a.name, b.name))) {
      rows.push({ kind: "dir", depth, path: sub.path, name: sub.name, items: sub.items });
      if (!collapsed.has(sub.path)) walk(sub, depth + 1);
    }
    for (const f of [...d.files].sort((a, b) => cmp(a.name, b.name))) rows.push({ kind: "file", depth, name: f.name, item: f.item });
  };
  walk(build(items, pathOf), 0);
  return rows;
}

/** Paths of every folder of the tree (as shown, after joining): for «Comprimi tutto». */
export function treeDirs<T>(items: T[], pathOf: (t: T) => string): string[] {
  return treeRows(items, pathOf, new Set()).flatMap((r) => (r.kind === "dir" ? [r.path] : []));
}
