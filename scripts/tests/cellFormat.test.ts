// Tests of the cells of the dashboard tables: node --experimental-strip-types scripts/tests/cellFormat.test.ts
import assert from "node:assert/strict";
import { columnKind, compareCells, formatCell, statusTone } from "../../src/lib/cellFormat.ts";

assert.equal(columnKind("id", ["1", "2", "30"]), "number");
assert.equal(columnKind("ore", ["1,5", "2", "", "x"]), "text", "under 80% numbers");
assert.equal(columnKind("ore", ["1,5", "2", "3", "4", "x"]), "number");
assert.equal(columnKind("scadenza", ["2026-11-23", "2026-12-01T09:30:00Z"]), "date");
assert.equal(columnKind("fatturabile", ["true", "false"]), "bool");
assert.equal(columnKind("Priorità", ["alta"]), "status");
assert.equal(columnKind("link", ["https://x.it/a"]), "url");
assert.equal(columnKind("nome", []), "text");

const now = new Date(2026, 10, 23);
assert.equal(formatCell("number", "12345.5", now), "12.345,5");
assert.equal(formatCell("date", "2026-11-23", now), "23/11");
assert.equal(formatCell("date", "2025-01-02", now), "02/01/2025");
assert.match(formatCell("date", "2026-11-23T18:30:00", now), /^23\/11 18:30$/);
assert.equal(formatCell("bool", "true"), "✓");
assert.equal(formatCell("bool", "no"), "—");
assert.equal(formatCell("number", "n/d"), "n/d");

assert.equal(statusTone("Alta"), "red");
assert.equal(statusTone("in progress"), "blue");
assert.equal(statusTone("In corso"), "blue");
assert.equal(statusTone("done"), "green");
assert.equal(statusTone("open"), "gray");
assert.equal(statusTone("boh"), "none");

const sort = (kind: Parameters<typeof compareCells>[0], v: string[], dir: 1 | -1 = 1) => [...v].sort((a, b) => compareCells(kind, a, b, dir));
assert.deepEqual(sort("number", ["10", "", "9", "1,5"]), ["1,5", "9", "10", ""]);
assert.deepEqual(sort("number", ["10", "", "9"], -1), ["10", "9", ""], "empty last also descending");
assert.deepEqual(sort("text", ["task 10", "task 9", "Alfa"]), ["Alfa", "task 9", "task 10"]);
assert.deepEqual(sort("status", ["bassa", "alta", "media"]), ["alta", "media", "bassa"]);
console.log("cellFormat: ok");

// Values of numbers, charts and bars.
import { formatValue } from "../../src/lib/cellFormat.ts";
assert.equal(formatValue(7.5, "hours"), "7:30");
assert.equal(formatValue(95, "minutes"), "1:35");
assert.equal(formatValue(-30, "minutes"), "-0:30");
assert.equal(formatValue(45.25, "percent"), "45,3%");
assert.match(formatValue(12345.5, "euro"), /^12\.345,50\s€$/);
assert.equal(formatValue(12345.678), "12.345,68");
assert.equal(formatValue(NaN), "—");
console.log("formatValue: ok");

// Colour rules, row filters (dashboard tables and lists).
import { applyFilters, cellNumber, filterColumns, ruleTone, valueCounts } from "../../src/lib/cellFormat.ts";
assert.equal(statusTone("UP"), "green");
assert.equal(statusTone("DOWN"), "red");
assert.equal(cellNumber("99,34%"), 99.34);
assert.equal(cellNumber("178 ms"), 178);
assert.equal(cellNumber("1.234,5 €"), 1234.5);
assert.equal(cellNumber("-3"), -3);
assert.equal(cellNumber("n/d"), undefined);
const uptime = [
  { op: "<", value: 98, tone: "red" },
  { op: "<", value: 99.5, tone: "amber" },
  { op: ">=", value: 99.5, tone: "green" },
] as const;
assert.equal(ruleTone([...uptime], "97%"), "red");
assert.equal(ruleTone([...uptime], "99.34%"), "amber", "the first rule that holds");
assert.equal(ruleTone([...uptime], "100%"), "green");
assert.equal(ruleTone([...uptime], ""), undefined);
assert.equal(ruleTone([...uptime], "n/d"), undefined);
assert.equal(ruleTone([{ op: "=", value: "down", tone: "red" }], "DOWN"), "red", "text equality ignores case");
assert.equal(ruleTone([{ op: "!=", value: "ok", tone: "amber" }], "ko"), "amber");
assert.equal(ruleTone([{ op: "contains", value: "scad", tone: "red" }], "Scaduto"), "red");
assert.equal(ruleTone([{ op: "<", value: "14", tone: "red" }], "7 gg"), "red", "a number given as text");
assert.equal(ruleTone(undefined, "1"), undefined);

const cols = ["monitor", "gruppo", "stato", "ms"];
const rows = [
  ["a", "Portale", "UP", "10"],
  ["b", "Portale", "DOWN", "20"],
  ["c", "Infra", "UP", "30"],
  ["d", "Infra", "UP", "40"],
];
const kinds = cols.map((c, j) => columnKind(c, rows.map((r) => r[j])));
assert.deepEqual(filterColumns(cols, rows, kinds), ["gruppo", "stato"], "unique names and numbers have no chips");
assert.deepEqual(filterColumns(cols, rows, kinds, ["ms", "nessuna"]), ["ms"], "the given ones, if they exist");
assert.deepEqual(valueCounts(rows, 1), [["Portale", 2], ["Infra", 2]]);
assert.equal(applyFilters(rows, cols, undefined), rows);
assert.deepEqual(applyFilters(rows, cols, { gruppo: ["Infra"] }).map((r) => r[0]), ["c", "d"]);
assert.deepEqual(applyFilters(rows, cols, { gruppo: ["Infra", "Portale"], stato: ["UP"] }).map((r) => r[0]), ["a", "c", "d"], "OR within a column, AND between columns");
assert.deepEqual(applyFilters(rows, cols, { gruppo: [] }, "down").map((r) => r[0]), ["b"], "search in any column, no case");
assert.deepEqual(applyFilters(rows, cols, { assente: ["x"] }).length, 4, "a column that is gone does not filter");
console.log("cellFormat (regole e filtri): ok");
