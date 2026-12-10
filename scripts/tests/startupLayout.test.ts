// Tests of the startup layout: node --experimental-strip-types scripts/tests/startupLayout.test.ts
import assert from "node:assert/strict";
import { capturable, captureLayout, cleanLayout, layoutResources, migrateStartup, moveTab, removeTab } from "../../src/lib/startupLayout.ts";

// The old «Dashboard» at startup becomes a layout with the Dashboard on the left.
{
  const m = migrateStartup({ startup: "dashboard" as unknown, startupLayout: null });
  assert.equal(m.startup, "layout");
  assert.deepEqual(m.startupLayout, { left: "tool\tdashboard", right: [], cur: 0, sections: {} });
  assert.deepEqual(migrateStartup({ startup: "home" }), { startup: "home" });
}

// Impostazioni and Guida are not a place to start from.
{
  assert.equal(capturable("tool\tsettings"), false);
  assert.equal(capturable("tool\thelp"), false);
  assert.equal(capturable(null), false);
  assert.equal(capturable("ws\tsrv1\tfiles"), true);
}

// Capture keeps the sections of the panes shown, the left server's from its key.
{
  const l = captureLayout("ws\tsrv1\tdb1", ["srv2", "tool:notes", "web:p1", "srv1~2"], 1, { srv1: "files", srv2: "terminal", srv3: "home", "srv1~2": "logs" });
  assert.deepEqual(l, { left: "ws\tsrv1\tdb1", right: ["srv2", "tool:notes", "web:p1", "srv1~2"], cur: 1, sections: { srv2: "terminal", "srv1~2": "logs", srv1: "db1" } });
  assert.equal(captureLayout("tool\thome", [], 3, {}).cur, 0);
}

// Deleted servers and pages go away; the tab in front stays in front, or the first one.
{
  const l = { left: "ws\tgone\thome", right: ["srv2", "web:old", "tool:notes"], cur: 2, sections: {} };
  const known = { server: (id: string) => id === "srv2", web: () => false };
  const c = cleanLayout(l, known);
  assert.equal(c.left, "tool\thome");
  assert.deepEqual(c.right, ["srv2", "tool:notes"]);
  assert.equal(c.cur, 1);
  assert.equal(cleanLayout({ ...l, cur: 1 }, known).cur, 0);
  assert.equal(cleanLayout({ ...l, left: "web\tp" }, { server: () => true, web: () => true }).left, "web\tp");
  // A personal dashboard on the right is not a server: it stays (a deleted one closes in the app).
  assert.deepEqual(cleanLayout({ ...l, right: ["board:v1", "srv2"] }, known).right, ["board:v1", "srv2"]);
  assert.deepEqual(captureLayout("tool\tdashboard", ["board:v1"], 0, { "board:v1": "home" }).sections, {});
}

// Reorder and remove: the tab in front follows.
{
  const l = { left: "tool\thome", right: ["a", "b", "c"], cur: 0, sections: { a: "files", b: "home" } };
  const m = moveTab(l, 0, 1);
  assert.deepEqual(m.right, ["b", "a", "c"]);
  assert.equal(m.cur, 1);
  assert.equal(moveTab(l, 0, -1), l);
  const r = removeTab(l, 0);
  assert.deepEqual(r.right, ["b", "c"]);
  assert.equal(r.cur, 0);
  assert.deepEqual(r.sections, { b: "home" });
  // The left server's section stays when its second copy goes.
  assert.deepEqual(removeTab({ ...l, left: "ws\ta\tfiles" }, 0).sections, { a: "files", b: "home" });
}

// Resources to connect: the sections that are resources.
{
  const l = { left: "ws\ts\tdb1", right: ["s~2"], cur: 0, sections: { s: "db1", "s~2": "terminal", t: "db1" } };
  assert.deepEqual(layoutResources(l, (id) => id.startsWith("db")), ["db1"]);
}
