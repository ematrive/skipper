// Tests of the sidebar's list of servers: node --experimental-strip-types scripts/tests/serverList.test.ts
import assert from "node:assert/strict";
import { DEFAULT_PREFS, groupShown, normalizePrefs, orderGroups, orderServers, passesFilter, placeGroupName, placeServer, toggleHiddenGroup } from "../../src/lib/serverList.ts";

// Garbage and missing values: the defaults; good values kept.
assert.deepEqual(normalizePrefs(null), DEFAULT_PREFS);
assert.deepEqual(normalizePrefs({ sort: "bogus", row: { kind: false, count: "x" }, filter: { kind: "tag", tag: "" }, groupOrder: ["a", 3, "a", ""] } as never), {
  ...DEFAULT_PREFS,
  groupOrder: ["a"],
  row: { kind: false, count: true, team: true, lock: true },
});
assert.deepEqual(normalizePrefs({ filter: { kind: "tag", tag: "erp" } }).filter, { kind: "tag", tag: "erp" });
assert.deepEqual(normalizePrefs({ filter: { kind: "alert", tag: "x" } as never }).filter, { kind: "alert" });

// Workspaces: by name (numbers as numbers), «Senza workspace» first; those moved by hand first.
const names = ["Cliente 10", "Senza workspace", "beta", "Cliente 2"];
assert.deepEqual(orderGroups(names, DEFAULT_PREFS), ["Senza workspace", "beta", "Cliente 2", "Cliente 10"]);
let p = placeGroupName(DEFAULT_PREFS, orderGroups(names, DEFAULT_PREFS), "Cliente 10", "beta");
assert.deepEqual(orderGroups(names, p), ["Senza workspace", "Cliente 10", "beta", "Cliente 2"]);
p = placeGroupName(p, orderGroups(names, p), "Senza workspace", null);
assert.deepEqual(orderGroups(names, p), ["Cliente 10", "beta", "Cliente 2", "Senza workspace"]);
// A new workspace: after those placed, by name; one placed and now missing keeps its place for later.
assert.deepEqual(orderGroups([...names, "alfa"], p), ["Cliente 10", "beta", "Cliente 2", "Senza workspace", "alfa"]);
const q = placeGroupName(p, ["beta", "Cliente 2"], "Cliente 2", "beta");
assert.deepEqual(q.groupOrder, ["Cliente 2", "beta", "Cliente 10", "Senza workspace"]);
assert.equal(placeGroupName(p, orderGroups(names, p), "beta", "Cliente 2"), p, "already there");

// Hidden workspaces: shown when searching or with «mostra anche i nascosti».
const h = toggleHiddenGroup(DEFAULT_PREFS, "beta");
assert.ok(!groupShown(h, "beta", false) && groupShown(h, "beta", true) && groupShown({ ...h, showHidden: true }, "beta", false));
assert.deepEqual(toggleHiddenGroup(h, "beta").hiddenGroups, []);

// Servers: by name, by last use (a resource counts for its server), by hand.
const srv = [{ id: "a", name: "web 10" }, { id: "b", name: "Web 2" }, { id: "c", name: "db" }];
const ids = (l: { id: string }[]) => l.map((x) => x.id).join("");
assert.equal(ids(orderServers(srv, DEFAULT_PREFS)), "cba");
assert.equal(ids(orderServers(srv, { ...DEFAULT_PREFS, sort: "recent" }, ["r-a", "c"], (id) => (id === "a" ? ["r-a"] : []))), "acb");
let m = { ...DEFAULT_PREFS, sort: "manual" as const };
assert.equal(ids(orderServers(srv, m)), "cba", "nothing placed yet: by name");
m = placeServer(m, ["c", "b", "a"], "a", "c");
assert.equal(ids(orderServers(srv, m)), "acb");
// Another workspace's servers keep their place in the saved order.
m = { ...m, serverOrder: ["x", "a", "c", "b", "y"] };
m = placeServer(m, ["a", "c", "b"], "b", null);
assert.deepEqual(m.serverOrder, ["x", "a", "c", "b", "y"]);
m = placeServer(m, ["a", "c", "b"], "b", "a");
assert.deepEqual(m.serverOrder, ["x", "b", "a", "c", "y"]);

// Filters.
const facts = { production: true, open: false, alert: false, tags: ["erp"] };
assert.ok(passesFilter(null, facts) && passesFilter({ kind: "prod" }, facts) && !passesFilter({ kind: "open" }, facts) && passesFilter({ kind: "tag", tag: "erp" }, facts) && !passesFilter({ kind: "tag", tag: "x" }, facts));

console.log("serverList: ok");
