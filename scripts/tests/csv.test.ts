// CSV and the new file types: node --experimental-strip-types scripts/tests/csv.test.ts
import assert from "node:assert/strict";
import { checkCsv, csvFieldAt, detectSeparator, fieldText, parseCsv } from "../../src/features/files/csv.ts";
import { checkJsonLines } from "../../src/features/files/checks.ts";
import { detectType } from "../../src/features/files/fileTypes.ts";

// Separator.
assert.equal(detectSeparator("codice;descrizione;prezzo\n1;vite;0,10\n2;dado;0,05\n"), ";");
assert.equal(detectSeparator("a,b,c\n1,2,3\n4,5,6\n"), ",");
assert.equal(detectSeparator("a\tb\n1\t2\n"), "\t");
assert.equal(detectSeparator('nome;note\n"Rossi, Mario";"a, b, c"\n"Bianchi";"x"\n'), ";");

// Fields: quotes, "" and a line break inside quotes; CRLF.
const t = 'a,b\n"x ""y""","riga 1\nriga 2"\r\n3,4\n';
const { rows, unclosed } = parseCsv(t, ",");
assert.equal(unclosed, null);
assert.equal(rows.length, 3);
assert.deepEqual(rows[1].fields.map((f) => fieldText(t, f)), ['x "y"', "riga 1\nriga 2"]);
assert.deepEqual(rows[2].fields.map((f) => fieldText(t, f)), ["3", "4"]);
assert.equal(parseCsv("", ",").rows.length, 0);

// Checks: a short row (warning), blank lines ignored, an unclosed quote (error).
const p = checkCsv("a;b;c\n1;2;3\n\n4;5\n");
assert.equal(p.length, 1);
assert.equal(p[0].severity, "warning");
assert.match(p[0].message, /2 colonne invece di 3/);
assert.equal("a;b;c\n1;2;3\n\n4;5\n".slice(p[0].from, p[0].to), "4;5");
const q = checkCsv('a,b\n"aperta,2\n3,4\n');
assert.ok(q.some((x) => x.severity === "error" && /virgolette/.test(x.message)));
assert.deepEqual(checkCsv("a,b\n1,2\n"), []);

// Column under the cursor, with the header's name.
const c = "codice;descrizione\n12;vite\n";
assert.deepEqual(csvFieldAt(c, c.indexOf("vite") + 1), { col: 2, name: "descrizione" });
assert.deepEqual(csvFieldAt(c, c.indexOf("12")), { col: 1, name: "codice" });

// JSON Lines: each line on its own, offsets in the whole text.
const jl = '{"a":1}\n{"b":}\n\n[1,2]\n';
const e = checkJsonLines(jl);
assert.equal(e.length, 1);
assert.ok(e[0].from >= jl.indexOf('{"b"') && e[0].from < jl.indexOf("[1"));
assert.deepEqual(checkJsonLines('{"a":1}\n'), []);

// Types from the name (and the first line).
assert.equal(detectType("listino.csv"), "csv");
assert.equal(detectType("export.TSV"), "csv");
assert.equal(detectType("sinlog-core.service"), "ini");
assert.equal(detectType("backup.timer"), "ini");
assert.equal(detectType("worker.conf", "[program:worker]"), "ini");
assert.equal(detectType("nginx.conf", "user www-data;"), "nginx");
assert.equal(detectType("default.conf", "server {"), "nginx");
assert.equal(detectType("supervisord.conf"), "ini");
assert.equal(detectType("mosquitto.conf"), "ini");
assert.equal(detectType("events.jsonl"), "jsonl");
assert.equal(detectType("base.html.twig"), "jinja");
assert.equal(detectType("hosts.yml.j2"), "jinja");
assert.equal(detectType("api.http"), "http");

console.log("csv ok");
