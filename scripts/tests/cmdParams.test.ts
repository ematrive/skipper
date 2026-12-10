// `{{nome}}` of Comandi rapidi and Comandi su più server: node --experimental-strip-types scripts/tests/cmdParams.test.ts
import assert from "node:assert/strict";
import { fillParams, params, shQuote } from "../../src/lib/cmdParams.ts";

assert.deepEqual(params("grep {{testo}} {app}/x | head -{{ n }} {{testo}}"), ["testo", "n"]);
// docker --format templates are not placeholders.
assert.deepEqual(params("docker ps --format '{{.Names}} {{json .}}'"), []);
assert.equal(shQuote("it's"), `'it'\\''s'`);
assert.equal(fillParams("grep {{testo}} log", { testo: "a b; rm" }), "grep 'a b; rm' log");
assert.equal(fillParams("echo {{x}}", {}), "echo ''");
console.log("cmdParams: ok");
