// Tests of «Servizi MCP»: node --experimental-strip-types scripts/tests/mcpForm.test.ts
import assert from "node:assert/strict";
import { buildArgs, fieldsOf, fillValues, placeholders, prettyText, tableOf } from "../../src/lib/mcpForm.ts";

const schema = {
  type: "object",
  properties: {
    task_id: { type: "integer", description: "Id del task" },
    hours: { type: "number" },
    note: { type: ["string", "null"] },
    billable: { type: "boolean" },
    status: { type: "string", enum: ["open", "done"] },
    tags: { type: "array", items: { type: "string" } },
    filter: { type: "object" },
  },
  required: ["task_id", "hours"],
};
const f = fieldsOf(schema);
assert.deepEqual(
  f.map((x) => [x.name, x.type, x.required]),
  [
    ["task_id", "integer", true],
    ["hours", "number", true],
    ["note", "string", false],
    ["billable", "boolean", false],
    ["status", "enum", false],
    ["tags", "list", false],
    ["filter", "json", false],
  ],
);
assert.ok(f.find((x) => x.name === "note")!.long);
assert.deepEqual(fieldsOf(undefined), []);

assert.deepEqual(buildArgs(f, { task_id: "42", hours: "1,5", note: "", tags: "a, b", billable: "1", filter: '{"x":1}' }), { args: { task_id: 42, hours: 1.5, tags: ["a", "b"], billable: true, filter: { x: 1 } } });
assert.match(buildArgs(f, { hours: "2" }).error!, /task_id/);
assert.match(buildArgs(f, { task_id: "4.2", hours: "2" }).error!, /intero/);
assert.match(buildArgs(f, { task_id: "4", hours: "2", filter: "{" }).error!, /JSON/);

// Saved calls: {{nome}} asked when they run, as is (not shell-quoted).
const saved = { task_id: "{{task}}", hours: "{{ore}}", note: "lavoro su {{task}}" };
assert.deepEqual(placeholders(saved), ["task", "ore"]);
assert.deepEqual(fillValues(saved, { task: "7", ore: "2" }), { task_id: "7", hours: "2", note: "lavoro su 7" });

// Results: a list of objects (also inside an object, or as JSON text) is a table.
assert.deepEqual(tableOf({ structured: { tasks: [{ id: 1, name: "A" }, { id: 2, extra: { y: 1 } }], total: 2 }, text: "" }), { columns: ["id", "name", "extra"], rows: [["1", "A", ""], ["2", "", '{"y":1}']] });
assert.deepEqual(tableOf({ structured: null, text: '[{"a":1}]' }), { columns: ["a"], rows: [["1"]] });
assert.equal(tableOf({ structured: null, text: "Ore registrate." }), null);
assert.equal(tableOf({ structured: null, text: '{"a":[1,2]}' }), null);
assert.equal(prettyText('{"a":1}').text, '{\n  "a": 1\n}');
assert.equal(prettyText("ciao").json, false);
console.log("mcpForm: ok");
