// Tests of the boxes built by Claude in «Servizi MCP»: node --experimental-strip-types scripts/tests/recipe.test.ts
import assert from "node:assert/strict";
import { callValue, resolveDates, resolveVars, shape, usesVars } from "../../src/lib/recipe.ts";

// Dates in the arguments (Wednesday 25/11/2026).
const wed = new Date(2026, 10, 25, 10);
assert.deepEqual(resolveDates({ from: "{{lunedi}}", to: "{{ oggi }}", list: ["{{ieri}}"], n: 3, m: "{{inizio_mese}}" }, wed), { from: "2026-11-23", to: "2026-11-25", list: ["2026-11-24"], n: 3, m: "2026-11-01" });

assert.deepEqual(callValue({ structured: { a: 1 }, text: "x" }), { a: 1 });
assert.deepEqual(callValue({ structured: null, text: "[1,2]" }), [1, 2]);
assert.equal(callValue({ structured: null, text: "ciao" }), "ciao");

// Shapes.
assert.deepEqual(shape("table", [{ id: 1, n: "A" }, { id: 2, x: { y: 1 } }]), { render: "table", columns: ["id", "n", "x"], rows: [["1", "A", ""], ["2", "", '{"y":1}']] });
assert.deepEqual(shape("table", { columns: ["a"], rows: [[1], 2] }), { render: "table", columns: ["a"], rows: [["1"], ["2"]] });
assert.throws(() => shape("table", "x"), /array di oggetti/);
assert.deepEqual(shape("list", [{ name: "Task", subtitle: "alta" }, "due"]), { render: "list", items: [{ title: "Task", subtitle: "alta", badge: undefined, meta: undefined, url: undefined, group: undefined, done: undefined, data: { name: "Task", subtitle: "alta" } }, { title: "due" }] });
assert.deepEqual(shape("kpi", { Ore: 7.5, Task: 3 }).items.map((i) => i.value), ["7.5", "3"]);
{
  const st = shape("status", { items: [{ name: "Portale", status: "UP", value: "178 ms", group: "Prod" }, { label: "Kuma", tone: "red" }, { label: "x", tone: "viola" }] });
  assert.equal(st.render, "status");
  const items = st.render === "status" ? st.items : [];
  assert.deepEqual([items[0].label, items[0].status, items[0].value, items[0].group, items[0].data?.name], ["Portale", "UP", "178 ms", "Prod", "Portale"]);
  assert.equal(items[1].tone, "red");
  assert.equal(items[2].tone, undefined, "an unknown tone is dropped");
  assert.throws(() => shape("status", "x"), /per «status»/);
}
assert.equal((shape("markdown", { a: 1 }) as { text: string }).text.startsWith("```json"), true);
assert.deepEqual(shape("bar", [{ label: "lun", value: "2" }, { label: "mar", value: 3 }]), { render: "bar", labels: ["lun", "mar"], series: [{ name: "", values: [2, 3] }] });
assert.throws(() => shape("line", 5), /labels/);
console.log("recipe: ok");

// Richer shapes.
import { minutesOf } from "../../src/lib/recipe.ts";
const l = shape("list", [{ title: "A", meta: "2026-11-27", url: "https://x", group: "Sito", done: true }]);
assert.deepEqual(l.items[0], { title: "A", subtitle: undefined, badge: undefined, meta: "2026-11-27", url: "https://x", group: "Sito", done: true, data: { title: "A", meta: "2026-11-27", url: "https://x", group: "Sito", done: "true" } });
const k = shape("kpi", [{ label: "Ore", value: 6.5, format: "hours", target: 8, delta: -10, deltaGood: "down", trend: [1, "2", "x"] }]) as Extract<ReturnType<typeof shape>, { render: "kpi" }>;
assert.deepEqual([k.items[0].num, k.items[0].target, k.items[0].delta, k.items[0].deltaGood, k.items[0].trend], [6.5, 8, -10, "down", [1, 2, 0]]);
const b = shape("bar", { items: [{ label: "x", value: 2 }], format: "hours", horizontal: true });
assert.deepEqual([b.render, (b as { horizontal?: boolean }).horizontal, (b as { format?: string }).format], ["bar", true, "hours"]);
assert.deepEqual(shape("donut", { items: [{ label: "Sito", value: 3 }, { name: "Gest", value: -1 }], format: "hours" }), { render: "donut", items: [{ label: "Sito", value: 3 }, { label: "Gest", value: 0 }], format: "hours" });
assert.deepEqual(shape("progress", [{ label: "T", value: 5, max: 8 }]), { render: "progress", items: [{ label: "T", value: 5, max: 8, format: undefined, tone: undefined }] });
assert.equal(minutesOf("09:05"), 545);
assert.equal(minutesOf("2026-11-23T14:30:00"), 870);
assert.equal(minutesOf("boh"), undefined);
assert.deepEqual(shape("timeline", [{ label: "sito", start: "09:00", end: "11:10" }, { label: "x", start: "12:00", end: "11:00" }]), { render: "timeline", items: [{ label: "sito", start: 540, end: 670, group: "sito" }] });
assert.throws(() => shape("timeline", [{ label: "x", start: "a", end: "b" }]), /HH:MM/);
console.log("recipe shapes: ok");

// Row actions: the row's values in the arguments, dates, links.
import { actionUrl, actionValues } from "../../src/lib/recipe.ts";
const act = { label: "Fatto", tool: "update_task", args: { id: "{{id}}", status: "done", note: "chiuso il {{oggi}} da {{ nome }}", n: 2, ignoto: "{{boh}}" } };
const { note, ...rest } = actionValues(act, { id: "42", nome: "Ema" });
assert.deepEqual(rest, { id: "42", status: "done", n: "2", ignoto: "{{boh}}" }, "an unknown field stays as written");
assert.match(note, /^chiuso il \d{4}-\d{2}-\d{2} da Ema$/);
assert.equal(actionUrl({ label: "Apri", tool: "-", args: { url: "{{link}}" } }, { link: "https://t/41" }), "https://t/41");
assert.equal(actionUrl(act, { id: "1" }), null);
console.log("recipe actions: ok");

// Variables of a dashboard.
assert.deepEqual(resolveVars({ q: "stato={{var.stato}}", list: ["{{ var.periodo }}"], n: 1, d: "{{oggi}}" }, { stato: "aperto", periodo: "settimana" }), { q: "stato=aperto", list: ["settimana"], n: 1, d: "{{oggi}}" });
assert.throws(() => resolveVars({ q: "{{var.manca}}" }, {}), /manca/);
assert.equal(usesVars({ calls: [{ tool: "t", args: { p: "{{var.periodo}}" } }], transform: "", render: "kpi" }), true);
assert.equal(usesVars({ calls: [{ tool: "t" }], transform: "return vars.periodo", render: "kpi" }), true);
assert.equal(usesVars({ calls: [{ tool: "t", args: { p: "{{oggi}}" } }], transform: "return results[0].variabili", render: "kpi" }), false);
console.log("recipe vars: ok");
