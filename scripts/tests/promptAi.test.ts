// Tests of «Prompt» and Claude: node --experimental-strip-types scripts/tests/promptAi.test.ts
import assert from "node:assert/strict";
import { appendAnswer, appendLine, atQuery, briefText, changedEnough, draftContext, findQuote, hintsContext, interviewContext, isClaudePane, parseHints, parseIssues, parseQuestions, promptPlace, textToSend } from "../../src/lib/promptAi.ts";
import { firstPlaceholder, READY_TEMPLATES, withTemplate } from "../../src/lib/promptTemplates.ts";

// Answers: the JSON, also fenced or with words around it; at most 4 hints and 5 questions.
assert.deepEqual(parseHints('{"suggerimenti":[{"tipo":"domanda","testo":"Vale anche per gli archiviati?","aggiunta":"Il filtro vale per <...>"},{"tipo":"boh","testo":" Manca la verifica "},{"testo":""}]}'), [
  { tipo: "domanda", testo: "Vale anche per gli archiviati?", aggiunta: "Il filtro vale per <...>" },
  { tipo: "mancanza", testo: "Manca la verifica" },
]);
assert.equal(parseHints('```json\n{"suggerimenti":[]}\n```').length, 0);
assert.equal(parseHints('Ecco: {"suggerimenti":[{"testo":"a"},{"testo":"b"},{"testo":"c"},{"testo":"d"},{"testo":"e"}]} fine').length, 4);
assert.throws(() => parseHints("non so"), /non leggibile/);
assert.deepEqual(parseQuestions('{"domande":[{"domanda":"Quali utenti?","perche":"ambito","opzioni":["tutti"," admin ",3]}]}'), [{ domanda: "Quali utenti?", perche: "ambito", opzioni: ["tutti", "admin"] }]);
assert.throws(() => parseQuestions('{"suggerimenti":[]}'));

// Context.
const b = { branch: "main", status: " M a.ts", log: "abc Uno", claudeMd: "# Regole" };
assert.match(briefText(b, "Acme"), /^Progetto: Acme\n\nBranch: main\n\n[\s\S]*a\.ts[\s\S]*CLAUDE\.md/);
assert.equal(briefText(null), "");
assert.equal(hintsContext("bozza", "", []), "<bozza>\nbozza\n</bozza>");
assert.match(hintsContext("x", "P", ["già detto"]), /<progetto>\nP\n<\/progetto>\n\n<scartati>\n- già detto\n<\/scartati>$/);
assert.match(interviewContext("x", "", [{ domanda: "Chi?", risposta: "" }]), /- Chi\?\n  Risposta: \(saltata\)/);

// Typos don't ask Claude again; new words do.
assert.ok(!changedEnough("aggiungi il filtro clienti", "aggiungi il filtro client"));
assert.ok(changedEnough("aggiungi il filtro", "aggiungi il filtro per data e stato"));

// Joining the prompt.
assert.equal(appendLine("", "Riga"), "Riga\n");
assert.equal(appendLine("Testo.\n\n", "Riga"), "Testo.\n\nRiga\n");
assert.equal(appendLine("- uno\n- due\n", "- tre"), "- uno\n- due\n- tre\n");
assert.equal(appendAnswer("Fai X.", { domanda: "Per chi?", risposta: "Admin" }), "Fai X.\n\n## Chiarimenti\n\n- Per chi? Admin\n");
assert.equal(appendAnswer("Fai X.\n\n## Chiarimenti\n\n- Per chi? Admin\n", { domanda: "Come verifico?", risposta: "pnpm test" }), "Fai X.\n\n## Chiarimenti\n\n- Per chi? Admin\n- Come verifico? pnpm test\n");
assert.equal(appendAnswer("## Chiarimenti\n\n- a\n\n## Note\n\nn", { domanda: "Q", risposta: "R" }), "## Chiarimenti\n\n- a\n- Q R\n\n## Note\n\nn\n");
assert.equal(appendAnswer("Fai X.", { domanda: "Q", risposta: " " }), "Fai X.", "a question skipped adds nothing");

// Sending.
assert.equal(textToSend("  Fai X.\n\n", b, false), "Fai X.");
assert.equal(textToSend("! ls -la\n- poi", null, false), " ! ls -la\n- poi", "no shell mode in Claude Code");
assert.equal(textToSend("/clear la cache", null, false), " /clear la cache", "no slash command");
assert.match(textToSend("Fai X.", b, true), /^Fai X\.\n\n## Stato del repository\nBranch: `main`\n\nFile modificati:\n```\n M a\.ts\n```/);
assert.equal(textToSend("Fai X.", { branch: "", status: "", log: "", claudeMd: "x" }, true), "Fai X.");
assert.ok(isClaudePane("claude") && isClaudePane("2.1.337"));
assert.ok(!isClaudePane("zsh") && !isClaudePane("node") && !isClaudePane("vim"));

// `@` completion.
assert.equal(atQuery("vedi @src/fe"), "src/fe");
assert.equal(atQuery("@"), "");
assert.equal(atQuery("mail a me@acme"), null);
assert.equal(atQuery("vedi @src x"), null);

// Analizza: the most serious first, at most 8.
assert.deepEqual(
  parseIssues('{"problemi":[{"gravita":"bassa","problema":"b","citazione":""},{"gravita":"alta","problema":"a","citazione":"x","proposta":"p"},{"gravita":"?","problema":"m"},{"problema":""}]}'),
  [{ gravita: "alta", problema: "a", citazione: "x", proposta: "p" }, { gravita: "media", problema: "m", citazione: "" }, { gravita: "bassa", problema: "b", citazione: "" }],
);
assert.equal(parseIssues(JSON.stringify({ problemi: Array.from({ length: 12 }, (_, i) => ({ problema: `p${i}` })) })).length, 8);
assert.throws(() => parseIssues('{"domande":[]}'));
assert.deepEqual(findQuote("Aggiungi il Filtro clienti", "il filtro"), { from: 9, to: 18 });
assert.deepEqual(findQuote("riga uno\n  riga due", "uno riga"), { from: 5, to: 15 }, "spacing joined by Claude");
assert.equal(findQuote("testo", "altro (x)"), null);
assert.equal(findQuote("testo", ""), null);
assert.equal(draftContext("b", ""), "<bozza>\nb\n</bozza>");
assert.match(draftContext("b", "P"), /<progetto>\nP\n<\/progetto>$/);

// Templates: the cursor on the first placeholder; own templates by name.
assert.ok(READY_TEMPLATES.length >= 4 && READY_TEMPLATES.every((t) => t.body.includes("<")));
assert.deepEqual(firstPlaceholder("Correggi <cosa>."), { from: 9, to: 15 });
assert.deepEqual(firstPlaceholder("niente"), { from: 6, to: 6 });
const own = withTemplate([{ name: "Zeta", body: "z" }], { name: " Alfa ", body: "a" });
assert.deepEqual(own.map((t) => t.name), ["Alfa", "Zeta"]);
assert.deepEqual(withTemplate(own, { name: "alfa", body: "nuovo" }).map((t) => t.body), ["nuovo", "z"], "same name replaced");
assert.equal(withTemplate(own, { name: "", body: "x" }), own);

// Where a prompt is written: free only without a project; an unknown project is «orphan», never free.
{
  const ids = new Set(["p1"]);
  assert.equal(promptPlace({}, ids), "free");
  assert.equal(promptPlace({ project: null }, null), "free");
  assert.equal(promptPlace({ project: "p1" }, ids), "project");
  assert.equal(promptPlace({ project: "p9" }, ids), "orphan");
  // The list could not be read: as if the project were there (opened in Multitasking, never here).
  assert.equal(promptPlace({ project: "p9" }, null), "project");
}
