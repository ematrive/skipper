// Tests of the Assistente's text helpers: node --experimental-strip-types scripts/tests/ai.test.ts
import assert from "node:assert/strict";
import { firstFence, sanitizeForPty, stripFence } from "../../src/lib/aiText.ts";

assert.equal(stripFence("```sql\nSELECT 1;\n```"), "SELECT 1;");
assert.equal(stripFence("  feat: aggiunge X  \n"), "feat: aggiunge X");
assert.equal(stripFence("testo ```non``` recintato"), "testo ```non``` recintato", "only a whole-answer fence is removed");

assert.equal(firstFence("Ecco:\n```php\n<?php\n  echo 1;\n```\nHo tenuto entrambe."), "<?php\n  echo 1;");
assert.equal(firstFence("niente"), null);

// Never presses Enter, never ends a bracketed paste.
assert.equal(sanitizeForPty("ls -la\n"), "ls -la");
assert.equal(sanitizeForPty("ls -la\r"), "ls -la");
assert.equal(sanitizeForPty("```bash\ndf -h\n```"), "df -h");
assert.equal(sanitizeForPty("echo a\x1b[201~; rm -rf /tmp/x"), "echo a[201~; rm -rf /tmp/x");
assert.equal(sanitizeForPty("cd /srv\r\ngit status\n\n"), "cd /srv\ngit status");
assert.equal(sanitizeForPty("a\x03b\x04c\tz"), "abcz");
assert.ok(!/[\r\x1b]|\n$/.test(sanitizeForPty("x\n\r\x1b\n")));

console.log("ai: ok");

// «Nuova chat» and «Riassumi e ricomincia» (src/features/ai/chatReset.ts).
import { carriedItems, confirmBody, lastAnswer, questions, withCarry } from "../../src/features/ai/chatReset.ts";
{
  const items = [
    { kind: "user", text: "ciao" },
    { kind: "assistant", text: "risposta" },
    { kind: "note", text: "Preparo il riassunto…", tone: "info" },
    { kind: "tool", id: "t", name: "x", summary: "", state: "ok" },
    { kind: "assistant", text: "  Riassunto: box degli ordini fatto.  " },
  ] as const;
  assert.equal(questions([...items]), 1);
  assert.equal(lastAnswer([...items]), "Riassunto: box degli ordini fatto.");
  assert.equal(lastAnswer([...items].slice(0, 3)), "risposta");
  assert.equal(lastAnswer([...items].slice(2, 4)), "", "no answer after the request: nothing");
  assert.equal(lastAnswer([{ kind: "assistant", text: "vecchia" }, { kind: "user", text: "?" }]), "", "never an answer before the last question");
  assert.equal(withCarry(null, "domanda"), "domanda");
  assert.match(withCarry("R", "Dashboard «V» (id 1): domanda"), /^Contesto, riassunto della chat precedente:\n\nR\n\n---\n\nDashboard «V» \(id 1\): domanda$/);
  assert.equal(carriedItems("R")[1].kind, "assistant");
  const b = confirmBody({ busy: true, granted: ["cliente C"] });
  assert.ok(b.includes("si ferma") && b.includes("cliente C") && b.includes("15 secondi"));
  assert.ok(!confirmBody({ busy: false }).includes("si ferma"));
  console.log("chatReset: ok");
}
