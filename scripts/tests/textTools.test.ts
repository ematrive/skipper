// Tests of the editors' text tools: node --experimental-strip-types scripts/tests/textTools.test.ts
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { history, isolateHistory, undo } from "@codemirror/commands";
import { indentUnit } from "@codemirror/language";
import { selectionInfo, TOOLS } from "../../src/features/files/textTools.ts";
import { fileIndent, pasteCtx, reindentPasted } from "../../src/lib/pasteIndent.ts";

const t = (id: keyof typeof TOOLS, s: string) => TOOLS[id].run(s);
assert.equal(t("sortAsc", "b\na10\na2\nC\n"), "a2\na10\nb\nC\n");
assert.equal(t("sortDesc", "a\nc\nb"), "c\nb\na");
assert.equal(t("reverse", "1\n2\n3\n"), "3\n2\n1\n");
assert.equal(t("unique", "x\ny\nx\ny\nz\n"), "x\ny\nz\n");
assert.equal(t("trimEnd", "a  \nb\t\n"), "a\nb\n");
assert.equal(t("noEmpty", "a\n\n  \nb\n"), "a\nb\n");
assert.equal(t("upper", "perché"), "PERCHÉ");
assert.equal(t("title", "ciao l'amico di SINLOG"), "Ciao L'amico Di Sinlog");
assert.equal(t("b64enc", "è ok"), "w6ggb2s=");
assert.equal(t("b64dec", "w6ggb2s="), "è ok");
assert.throws(() => t("b64dec", "%%%"));
assert.equal(t("urlEnc", "a b&c=è"), "a%20b%26c%3D%C3%A8");
assert.equal(t("urlDec", "a+b%26c"), "a b&c");
assert.equal(t("jsonMin", '{\n  "a": [1, 2]\n}\n'), '{"a":[1,2]}\n');
assert.equal(t("jsonPretty", '{"a":1}'), '{\n  "a": 1\n}');
assert.throws(() => t("jsonPretty", "{nope"));
assert.equal(t("tabsToSpaces", "\tx"), "    x");
assert.equal(t("spacesToTabs", "        x    y"), "\t\tx    y");

const st = EditorState.create({ doc: "uno\ndue\ntre", selection: { anchor: 0, head: 6 } });
assert.equal(selectionInfo(st), "2 righe, 6 caratteri");
assert.equal(selectionInfo(EditorState.create({ doc: "x" })), null);
// Paste: the block moved to the cursor's level, its inner indentation kept.
{
  const sp = { tabSize: 4, tabs: false };
  // Copied in Skipper from mid-line (the first line's indentation known: 4), pasted after text on a line indented by 8.
  assert.equal(reindentPasted("foo() {\n        a();\n    }", { ...sp, blankBefore: false, base: 8, firstIndent: 4 }), "foo() {\n            a();\n        }");
  // The same from another app: the first line counts as it is (column 0).
  assert.equal(reindentPasted("foo() {\n    a();\n}", { ...sp, blankBefore: false, base: 8 }), "foo() {\n            a();\n        }");
  // Whole lines pasted on a blank line with the cursor at column 4.
  assert.equal(reindentPasted("        if (x) {\n            y();\n        }\n", { ...sp, blankBefore: true, base: 4 }), "if (x) {\n        y();\n    }\n");
  // Tabs become spaces; with tabs, spaces become tabs.
  assert.equal(reindentPasted("\ta\n\t\tb", { ...sp, blankBefore: true, base: 0 }), "a\n    b");
  assert.equal(reindentPasted("  a\n    b", { tabSize: 2, tabs: true, blankBefore: true, base: 2 }), "a\n\t\tb");
  // Blank lines stay empty; one line, nothing to do.
  assert.equal(reindentPasted("a\n    \n  b", { ...sp, blankBefore: false, base: 4 }), "a\n\n      b");
  assert.equal(reindentPasted("  solo", { ...sp, blankBefore: true, base: 8 }), null);
  // YAML: the relative indentation is the same.
  assert.equal(reindentPasted("db:\n  host: x\n  port: 1", { tabSize: 2, tabs: false, blankBefore: true, base: 2 }), "db:\n    host: x\n    port: 1");
  // Context from the state, and the file's indentation unit.
  const s1 = EditorState.create({ doc: "\tif (a) {\n\t\t\n\t}", extensions: [fileIndent({ tabs: true, width: 4 }), EditorState.tabSize.of(4)] });
  assert.equal(s1.facet(indentUnit), "\t");
  assert.deepEqual(pasteCtx(s1, 12), { blankBefore: true, base: 8, tabSize: 4, tabs: true });
  assert.equal(EditorState.create({ extensions: fileIndent({ tabs: false, width: 4 }) }).facet(indentUnit), "    ");
  // The first undo gives back the text as pasted.
  let s2 = EditorState.create({ doc: "x\n    ", selection: { anchor: 6 }, extensions: history() });
  s2 = s2.update(s2.replaceSelection("a\n  b"), { userEvent: "input.paste" }).state;
  const fixed = reindentPasted("a\n  b", { blankBefore: true, base: 4, tabSize: 4, tabs: false })!;
  s2 = s2.update({ changes: { from: 6, to: 6 + 5, insert: fixed }, annotations: isolateHistory.of("before"), userEvent: "input.paste" }).state;
  assert.equal(s2.doc.toString(), "x\n    a\n      b");
  undo({ state: s2, dispatch: (tr) => (s2 = tr.state) });
  assert.equal(s2.doc.toString(), "x\n    a\n  b");
  undo({ state: s2, dispatch: (tr) => (s2 = tr.state) });
  assert.equal(s2.doc.toString(), "x\n    ");
}
console.log("textTools: ok");
