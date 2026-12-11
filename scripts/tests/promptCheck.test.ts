// Tests of the local checks of «Prompt»: node --experimental-strip-types scripts/tests/promptCheck.test.ts
import assert from "node:assert/strict";
import { checkPrompt, normRule, repeatedRules } from "../../src/lib/promptCheck.ts";

const ids = (t: string, off: Parameters<typeof checkPrompt>[1] = []) => checkPrompt(t, off).missing.map((m) => m.id);

// A short start: nothing said missing yet.
assert.deepEqual(ids("aggiungi il filtro"), []);

const loose = "nella lista dei clienti voglio poter filtrare quelli archiviati e anche ordinare per data di creazione in modo comodo per tutti";
assert.deepEqual(ids(loose), ["verify", "refs"]);
assert.deepEqual(ids(loose, ["verify"]), ["refs"], "a check turned off");
const good = `${loose}, in @src/features/clients/ClientList.tsx. Verifica con pnpm test e provando a mano.`;
assert.deepEqual(ids(good), []);
assert.deepEqual(ids(`${loose} nel file \`ClientList\`, poi controlla`), [], "code in backticks counts as a reference");
assert.deepEqual(ids(`${loose} in src/lib/x.ts, i test devono passare`), []);

// A long prompt opening without its goal.
const filler = Array.from({ length: 90 }, (_, i) => `parola${i}`).join(" ");
assert.ok(ids(`Allora, oggi guardavo il codice.\nCi sono tante cose.\n${filler} test src/a.ts`).includes("goal"));
assert.ok(!ids(`Aggiungi l'esportazione in CSV.\n${filler} test src/a.ts`).includes("goal"));
assert.ok(!ids(`# Esportazione CSV\n${filler} test src/a.ts`).includes("goal"));

// Vague words, also in short prompts; «sistema» only as a verb opening a point.
const v = checkPrompt("- migliora la pagina\n- come prima, ecc.\n- sistema il login\n- il sistema di code");
assert.deepEqual(v.missing.find((m) => m.id === "vague")?.found, ["migliora", "come prima", "ecc.", "sistema"]);
assert.equal(checkPrompt("il sistema di code è lento").missing.length, 0);
assert.equal(checkPrompt("```\nmigliora()\n```").missing.length, 0, "code is not prose");

// Points opening with a pronoun are underlined.
const p = checkPrompt("- aggiungi il pulsante\n- questo deve essere blu\n  quella va tolta\nIl questo no");
assert.deepEqual(p.marks.filter((m) => m.id === "pronoun").map((m) => "- aggiungi il pulsante\n- questo deve essere blu\n  quella va tolta\nIl questo no".slice(m.from, m.to)), ["questo", "quella"]);
assert.ok(p.missing.some((m) => m.id === "pronoun"));
assert.equal(checkPrompt("- anche lì serve il filtro").marks.length, 1);
assert.equal(checkPrompt("- anche lìmite").marks.length, 0);

// A ban without the alternative is underlined; with it, not.
const text = "- non usare jQuery\n- non usare moment, usa date-fns\n- non toccare il core";
const n = checkPrompt(text);
assert.deepEqual(n.marks.filter((m) => m.id === "negation").map((m) => text.slice(m.from, m.to)), ["non usare"]);
assert.equal(n.marks[0].from, 2);
assert.equal(checkPrompt(text, ["negation", "pronoun"]).marks.length, 0);

// Rules repeated in 3 prompts: proposed for CLAUDE.md, unless there already or ignored.
const rule = "compila sempre con il limite di memoria";
const bodies = [`- ${rule}\n- altro`, `Fai X.\n\n* Compila sempre con il limite di memoria.`, `- [ ] ${rule}`, `# ${rule}\n\`\`\`\n${rule}\n\`\`\``, "corta corta"];
assert.equal(normRule("  - [x] Compila  sempre.  "), "compila sempre");
assert.deepEqual(repeatedRules(bodies, ""), [{ key: rule, text: rule, count: 3 }], "headings and code don't count");
assert.deepEqual(repeatedRules(bodies.slice(0, 2), ""), [], "two prompts are not enough");
assert.deepEqual(repeatedRules(bodies, "# Regole\n- Compila sempre con il limite di memoria!"), []);
assert.deepEqual(repeatedRules(bodies, "", [rule]), []);
assert.deepEqual(repeatedRules(["- usa pnpm", "- usa pnpm", "- usa pnpm"], ""), [], "fewer than 4 words");
assert.deepEqual(repeatedRules([`- ${rule}\n- ${rule}`, "x", "y"], ""), [], "counted once per prompt");
