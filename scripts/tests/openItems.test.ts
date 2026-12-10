// Tests of «In corso»: node --experimental-strip-types scripts/tests/openItems.test.ts
import assert from "node:assert/strict";
import { focusOpen, groupOpen, recentOpen, visibleOpen, openKey, openSnapshot, publishOpen, removeOpen, setPaneInfo, subscribeOpen, touchOpen, type OpenItem } from "../../src/lib/openstore.ts";

const item = (pane: string, section: string, tab?: string, extra: Partial<OpenItem> = {}): OpenItem => ({
  key: openKey(pane, section, tab),
  pane,
  section,
  tab,
  icon: tab ? "terminal" : "tool:terminal",
  title: tab ?? section,
  lastActive: 0,
  ...extra,
});

// Publishing replaces the owner's items; the same content does not notify again.
{
  let calls = 0;
  const un = subscribeOpen(() => calls++);
  publishOpen("a", [item("s1", "terminal"), item("s1", "terminal", "t1")]);
  assert.equal(calls, 1);
  publishOpen("a", [item("s1", "terminal"), item("s1", "terminal", "t1")]);
  assert.equal(calls, 1, "same content: no redraw");
  publishOpen("a", [item("s1", "terminal"), item("s1", "terminal", "t1", { status: "busy" })]);
  assert.equal(calls, 2);
  assert.equal(openSnapshot().items.find((i) => i.tab === "t1")?.status, "busy");
  removeOpen("a");
  assert.equal(openSnapshot().items.length, 0);
  un();
}

// Cards: one per pane, sections with their tabs, the most recently used card first.
{
  setPaneInfo("s1", { title: "Acme" });
  setPaneInfo("s2", { title: "Beta", production: true });
  publishOpen("s1-bar", [item("s1", "db1", undefined, { icon: "kind:mysql", title: "sinlog" }), item("s1", "terminal")]);
  publishOpen("s1-sql", [item("s1", "db1", "q1"), item("s1", "db1", "q2")]);
  publishOpen("s2-term", [item("s2", "terminal", "t1")]);
  publishOpen("web", [item("web:a", ""), item("web:b", "")]);
  touchOpen(openKey("s2", "terminal", "t1"));
  const g = groupOpen(openSnapshot().items, openSnapshot().panes);
  assert.equal(g[0].pane, "s2", "most recent first");
  assert.equal(g[0].info.production, true);
  // A tab whose section published no row still gets one.
  assert.equal(g[0].sections.length, 1);
  assert.deepEqual(g[0].sections[0].tabs.map((t) => t.tab), ["t1"]);
  assert.equal(g[0].sections[0].item.tab, undefined);
  const s1 = g.find((x) => x.pane === "s1")!;
  assert.equal(s1.info.title, "Acme");
  assert.deepEqual(s1.sections.map((s) => [s.item.title, s.tabs.length]), [["sinlog", 2], ["terminal", 0]]);
  // Web pages share one card.
  const web = g.find((x) => x.pane === "web:")!;
  assert.equal(web.info.title, "Pagine web");
  assert.equal(web.sections.length, 2);
  for (const o of ["s1-bar", "s1-sql", "s2-term", "web"]) removeOpen(o);
  setPaneInfo("s1", null);
  setPaneInfo("s2", null);
  assert.deepEqual(openSnapshot().panes, {});
}

// Jumping to a tab brings its section in front first, then the tab.
{
  const order: string[] = [];
  publishOpen("local", [item("local", "texts", undefined, { focus: () => order.push("section") }), item("local", "texts", "b1", { focus: () => order.push("tab") })]);
  focusOpen(openSnapshot().items.find((i) => i.tab === "b1")!);
  assert.deepEqual(order, ["section", "tab"]);
  assert.ok(openSnapshot().items.find((i) => i.tab === "b1")!.lastActive > 0);
  removeOpen("local");
}

// Rows marked onlyWithTabs (an empty Terminale, a resource not connected) count only with tabs.
{
  publishOpen("bar", [item("s1", "terminal", undefined, { onlyWithTabs: true }), item("s1", "db2", undefined, { onlyWithTabs: true }), item("s1", "host")]);
  assert.deepEqual(visibleOpen(openSnapshot().items).map((i) => i.section), ["host"]);
  publishOpen("term", [item("s1", "terminal", "t1")]);
  assert.deepEqual(visibleOpen(openSnapshot().items).map((i) => [i.section, i.tab]), [["terminal", undefined], ["host", undefined], ["terminal", "t1"]]);
  assert.deepEqual(groupOpen(openSnapshot().items, openSnapshot().panes)[0].sections.map((s) => s.item.section), ["terminal", "host"]);
  removeOpen("bar");
  removeOpen("term");
}

// ⌘K «Aperte» and ⌃Tab: one by one, a section with tabs through its tabs, the most recent first.
{
  setPaneInfo("s1", { title: "Acme" });
  publishOpen("bar", [item("s1", "db1", undefined, { title: "sinlog" }), item("s1", "host", undefined, { title: "Host" }), item("s1", "terminal", undefined, { onlyWithTabs: true })]);
  publishOpen("sql", [item("s1", "db1", "q1"), item("s1", "db1", "q2")]);
  touchOpen(openKey("s1", "db1", "q2"));
  const r = recentOpen(openSnapshot().items, openSnapshot().panes);
  assert.deepEqual(r.map((x) => x.it.key), ["s1|db1|q2", "s1|host|", "s1|db1|q1"]);
  assert.equal(r[0].where, "Acme › sinlog");
  assert.equal(r[1].where, "Acme");
  removeOpen("bar");
  removeOpen("sql");
  setPaneInfo("s1", null);
}

console.log("openItems: ok");
