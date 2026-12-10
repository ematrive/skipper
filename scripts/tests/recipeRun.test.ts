// Where the calls of a box go and when it runs on its own: node --experimental-strip-types scripts/tests/recipeRun.test.ts
import assert from "node:assert/strict";
import { actionServer, autoOk, describeCalls, permOf, serversOf, sourceOf, toolsReady, type RunCtx } from "../../src/lib/recipeRun.ts";

const tele = { id: "t", name: "tracker", kind: "http", enabled: true, defaultPerm: "allow", perms: { close_task: "ask" } };
const jira = { id: "j", name: "jira", kind: "http", enabled: true, defaultPerm: "ask" };
const cmd = { id: "c", name: "locale", kind: "stdio", enabled: true };
const ro = (name: string) => ({ name, annotations: { readOnlyHint: true } });
const tools = { t: [ro("my_tasks"), { name: "close_task" }], j: [ro("search")], c: [ro("x")] };

// On a server's page: "" is the page's server.
const page: RunCtx = { servers: [tele, jira], tools, page: tele };
assert.deepEqual(sourceOf({ server: "" }, page), { kind: "mcp", server: tele });
assert.deepEqual(sourceOf({ server: "skipper" }, page), { kind: "skipper" });
assert.deepEqual(sourceOf({ server: "tracker" }, page), { kind: "mcp", server: tele }, "a page's recipe naming its server by name");
assert.equal(autoOk([{ tool: "my_tasks" }, { server: "skipper", tool: "worklog_hours" }], page), true);
assert.equal(autoOk([{ tool: "close_task" }], page), false, "not read-only");

// On a personal dashboard: each call names its server, or is an API GET.
const board: RunCtx = { servers: [tele, jira, cmd], tools };
assert.deepEqual(sourceOf({ server: "" }, board), { kind: "missing", server: "" });
assert.deepEqual(sourceOf({ api: { request: "r" } }, board), { kind: "api" });
const calls = [{ server: "t", tool: "my_tasks" }, { api: { request: "r" } }, { server: "t", tool: "my_tasks" }];
assert.deepEqual(serversOf(calls, board).map((s) => s.id), ["t"]);
assert.equal(autoOk(calls, board), true);
assert.equal(autoOk([{ server: "j", tool: "search" }], board), false, "jira asks by default");
assert.equal(autoOk([{ server: "c", tool: "x" }], board), false, "stdio servers never run in boxes");
assert.equal(autoOk([{ server: "gone", tool: "x" }], board), false);
// Tools not loaded yet: not ready, not automatic.
assert.equal(toolsReady(calls, { ...board, tools: {} }), false);
assert.equal(autoOk(calls, { ...board, tools: {} }), false);
assert.equal(toolsReady([{ api: { request: "r" } }], { ...board, tools: {} }), true, "API only: nothing to load");

assert.equal(permOf(tele, "close_task"), "ask");
assert.equal(permOf(jira, "search"), "ask");
assert.equal(actionServer({ label: "Fatto", tool: "close_task" }, page)?.id, "t");
assert.equal(actionServer({ label: "Fatto", server: "j", tool: "x" }, board)?.id, "j");
assert.equal(actionServer({ label: "Fatto", tool: "x" }, board), undefined);

assert.deepEqual(describeCalls([{ server: "t", tool: "my_tasks", args: { a: 1 } }, { api: { request: "r1", query: { dal: "{{oggi}}" } } }], board, (id) => (id === "r1" ? "Ordini" : id)), ['• tracker: my_tasks {"a":1}', '• API: Ordini {"dal":"{{oggi}}"}']);
console.log("recipeRun: ok");
