// Tests of the sidebar order: node --experimental-strip-types scripts/tests/sidebarLayout.test.ts
import assert from "node:assert/strict";
import { addFolder, addItem, cleanUrl, DEFAULT_LAYOUT, editFolder, editItem, itemOf, removeItem, isHidden, normalizeLayout, placeGroup, placeTool, removeFolder, setHidden, toolGroup } from "../../src/lib/sidebarLayout.ts";

const ids = (l: typeof DEFAULT_LAYOUT) => [l.top.join(","), ...l.groups.map((g) => `${g.id}:${g.tools.join(",")}`)].join(" | ");

// Nothing saved: the default.
assert.equal(ids(normalizeLayout(null)), ids(DEFAULT_LAYOUT));

const prod = (l: typeof DEFAULT_LAYOUT) => l.groups.find((g) => g.id === "prod")!.tools;

// Reorder at the top, both directions.
let l = placeTool(DEFAULT_LAYOUT, "passwords", "top", "local");
assert.deepEqual(l.top, ["home", "assistance", "passwords", "local", "dashboard", "notes", "prompts", "news", "projects"]);
l = placeTool(l, "home", "top", "dashboard");
assert.deepEqual(l.top, ["assistance", "passwords", "local", "home", "dashboard", "notes", "prompts", "news", "projects"]);
// The default is left as it was.
assert.deepEqual(DEFAULT_LAYOUT.top, ["home", "assistance", "local", "dashboard", "passwords", "notes", "prompts", "news", "projects"]);

// Procedure out of its folder: before Dashboard, after it (= before Password), at the end of the top.
l = placeTool(DEFAULT_LAYOUT, "procedures", "top", "dashboard");
assert.deepEqual(l.top, ["home", "assistance", "local", "procedures", "dashboard", "passwords", "notes", "prompts", "news", "projects"]);
assert.deepEqual(prod(l), ["prodlog"]);
assert.deepEqual(placeTool(DEFAULT_LAYOUT, "procedures", "top", "passwords").top, ["home", "assistance", "local", "dashboard", "procedures", "passwords", "notes", "prompts", "news", "projects"]);
assert.deepEqual(placeTool(DEFAULT_LAYOUT, "procedures", "top", null).top, ["home", "assistance", "local", "dashboard", "passwords", "notes", "prompts", "news", "projects", "procedures"]);

// Into a folder: between two tools, at its end.
l = placeTool(DEFAULT_LAYOUT, "passwords", "multi", "multicmd");
assert.deepEqual(l.groups[0].tools, ["multi", "passwords", "multicmd"]);
assert.equal(toolGroup(l, "passwords"), "multi");
l = placeTool(l, "dashboard", "prod");
assert.deepEqual(prod(l), ["procedures", "prodlog", "dashboard"]);
// Never into the web pages' folder; nothing changes when it stays where it is.
assert.equal(placeTool(l, "multi", "web"), l);
assert.equal(placeTool(DEFAULT_LAYOUT, "local", "top", "dashboard"), DEFAULT_LAYOUT);
assert.equal(placeTool(DEFAULT_LAYOUT, "local", "top", "local"), DEFAULT_LAYOUT);
assert.equal(placeTool(DEFAULT_LAYOUT, "prodlog", "prod", null), DEFAULT_LAYOUT);
// A `before` not in that group: nothing.
assert.equal(placeTool(DEFAULT_LAYOUT, "local", "prod", "multi"), DEFAULT_LAYOUT);

// Folders: before another, last.
l = placeGroup(DEFAULT_LAYOUT, "compare", "multi");
assert.deepEqual(l.groups.map((g) => g.id), ["compare", "multi", "prod", "web", "mcp"]);
l = placeGroup(l, "compare", null);
assert.deepEqual(l.groups.map((g) => g.id), ["multi", "prod", "web", "mcp", "compare"]);
l = placeGroup(l, "web", "multi");
assert.deepEqual(l.groups.map((g) => g.id), ["web", "multi", "prod", "mcp", "compare"]);
assert.equal(placeGroup(DEFAULT_LAYOUT, "compare", "prod"), DEFAULT_LAYOUT);

// A saved layout: unknown ids out, duplicates once, missing tools and folders back in place.
const saved = { top: ["passwords", "ghost", "home", "home"], groups: [{ id: "prod", tools: ["procedures", "local"] }, { id: "nope", tools: ["x"] }, { id: "web", tools: ["diff"] }] };
const n = normalizeLayout(saved);
assert.deepEqual(n.top, ["passwords", "home", "assistance", "dashboard", "notes", "prompts", "news", "projects"]);
assert.deepEqual(n.groups.map((g) => g.id), ["multi", "compare", "prod", "web", "mcp"]);
assert.deepEqual(n.groups.find((g) => g.id === "prod")!.tools, ["procedures", "local", "prodlog"]);
assert.deepEqual(n.groups.find((g) => g.id === "compare")!.tools, ["diff", "datadiff", "profiles"]);
assert.deepEqual(n.groups.find((g) => g.id === "web")!.tools, []);
// Garbage: the default.
assert.equal(ids(normalizeLayout({ top: 3, groups: null } as never)), ids(DEFAULT_LAYOUT));

// Folders of the user: added last, tools moved in, renamed, deleted (tools back at the top).
let [f, fid] = addFolder(DEFAULT_LAYOUT, "  Clienti  ", "star");
assert.equal(fid, "f:6");
assert.deepEqual(f.groups.at(-1), { id: "f:6", tools: [], label: "Clienti", custom: true, icon: "star" });
assert.equal(addFolder(f, "")[0].groups.at(-1)!.label, "Nuova cartella");
f = placeTool(f, "notes", fid);
f = placeTool(f, "diff", fid);
assert.deepEqual(f.groups.at(-1)!.tools, ["notes", "diff"]);
// Survives normalization (and so a restart); a default folder renamed too.
f = editFolder(f, "prod", "Clienti in prod", "");
assert.deepEqual(normalizeLayout(JSON.parse(JSON.stringify(f))), f);
assert.equal(editFolder(f, fid, "", ""), f, "a folder of the user keeps a name");
assert.equal(editFolder(f, "prod", "", "").groups.find((g) => g.id === "prod")!.label, undefined, "empty: the default name");
assert.equal(removeFolder(f, "prod"), f, "default folders are not deleted");
const r = removeFolder(f, fid);
assert.ok(!r.groups.some((g) => g.id === fid));
assert.deepEqual(r.top.slice(-2), ["notes", "diff"]);
// A folder id that is not the user's and unknown: out.
assert.ok(!normalizeLayout({ top: [], groups: [{ id: "zzz", tools: [], custom: true }] } as never).groups.some((g) => g.id === "zzz"));

// Hidden: tools and folders, once; unknown ids dropped; deleting a folder drops it.
let h = setHidden(DEFAULT_LAYOUT, "news", true);
h = setHidden(h, "compare", true);
assert.equal(setHidden(h, "news", true), h);
assert.ok(isHidden(h, "news") && isHidden(h, "compare") && !isHidden(h, "notes"));
assert.deepEqual(normalizeLayout({ ...h, hidden: ["news", "ghost", "news", "compare"] }).hidden, ["news", "compare"]);
h = setHidden(setHidden(h, "news", false), "compare", false);
assert.equal(h.hidden, undefined);
[f, fid] = addFolder(DEFAULT_LAYOUT, "X");
assert.equal(removeFolder(setHidden(f, fid, true), fid).hidden, undefined);

// Shortcuts: added at the end of the top or of a folder, dragged like tools, renamed, removed.
let [sc, sid] = addItem(DEFAULT_LAYOUT, { kind: "pane", target: "srv1#logs", label: "Log di prod" });
assert.equal(sid, "s:1");
assert.equal(sc.top.at(-1), "s:1");
assert.deepEqual(itemOf(sc, sid), { id: "s:1", label: "Log di prod", kind: "pane", target: "srv1#logs" });
let sid2: string;
[sc, sid2] = addItem(sc, { kind: "url", url: "https://example.com/x", label: "Sito", icon: "globe" }, "prod");
assert.deepEqual(prod(sc), ["procedures", "prodlog", "s:2"]);
assert.equal(addItem(sc, { kind: "url", url: "https://e.com", label: "W" }, "web")[0].top.at(-1), "s:3", "never into the web pages' folder");
sc = placeTool(sc, sid, "top", "home");
assert.equal(sc.top[0], "s:1");
sc = editItem(sc, sid, "Log", "zap");
assert.equal(itemOf(sc, sid)!.label, "Log");
assert.equal(itemOf(sc, sid)!.icon, "zap");
assert.equal(editItem(sc, sid, "  ", "zap"), sc, "an empty name keeps the old one");
// Survives normalization; broken ones out; ones not placed anywhere at the end of the top.
assert.deepEqual(normalizeLayout(JSON.parse(JSON.stringify(sc))), sc);
const bad = normalizeLayout({
  top: ["s:9"],
  groups: [],
  items: [
    { id: "s:9", kind: "url", url: "javascript:alert(1)", label: "X" },
    { id: "s:8", kind: "query", queryId: "q", connId: "", label: "Q" },
    { id: "x:1", kind: "pane", target: "a", label: "A" },
    { id: "s:7", kind: "cmd", commandId: "c", serverId: "srv", label: "C" },
    { id: "s:7", kind: "pane", target: "dup", label: "Dup" },
  ],
} as never);
assert.deepEqual(bad.items!.map((i) => i.id), ["s:7"]);
assert.equal(bad.top.at(-1), "s:7");
assert.ok(!bad.top.includes("s:9"));
const rm = removeItem(sc, sid2);
assert.ok(!prod(rm).includes(sid2) && !rm.items!.some((i) => i.id === sid2));
assert.equal(removeItem(removeItem(rm, sid), sid).items, undefined);
// Typed addresses.
assert.equal(cleanUrl("example.com"), "https://example.com/");
assert.equal(cleanUrl("http://intranet:8080/a"), "http://intranet:8080/a");
assert.equal(cleanUrl("ftp://x"), null);
assert.equal(cleanUrl("javascript:alert(1)"), null);
assert.equal(cleanUrl(" "), null);

console.log("sidebarLayout: ok");
