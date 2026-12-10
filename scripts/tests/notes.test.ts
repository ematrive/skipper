// Tests of the «Note»: node --experimental-strip-types scripts/tests/notes.test.ts
import assert from "node:assert/strict";
import { EditorSelection, EditorState } from "@codemirror/state";
import { CompletionContext } from "@codemirror/autocomplete";
import { isUrl, linkSelection, onListItem, toggleMark, toggleTaskLines, wikiSource } from "../../src/lib/mdEdit.ts";
import { allTags, findNoteByTitle, fitCount, tagCounts, emptyNote, filterNotes, fromLocalInput, hiddenDone, matches, noteTitle, parseTags, snippet, snoozeTime, taskCount, toggleTask, toLocalInput, wordStats, type NoteItem } from "../../src/lib/noteText.ts";

// Tasks: counted and checked in the order of the text, as the Markdown preview numbers them;
// fenced code is not a task, quotes and nested items are.
const body = ["# Spesa", "- [ ] latte", "- [x] pane", "  - [ ] sotto", "```", "- [ ] nel codice", "```", "> - [ ] citata", "1. [ ] numerata", "- [ ]", "testo [ ]"].join("\n");
assert.deepEqual(taskCount(body), { open: 5, all: 6 });
let b = toggleTask(body, 0, true);
assert.ok(b.includes("- [x] latte"));
b = toggleTask(b, 1, false);
assert.ok(b.includes("- [ ] pane"));
b = toggleTask(b, 2, true);
assert.ok(b.includes("  - [x] sotto"));
b = toggleTask(b, 3, true);
assert.ok(b.includes("> - [x] citata") && b.includes("- [ ] nel codice"));
b = toggleTask(b, 5, true);
assert.ok(b.split("\n").includes("- [x]"));
assert.equal(toggleTask(body, 99, true), body);

// Titles and snippets.
assert.equal(noteTitle({ title: "  Riunione  ", body: "x" }), "Riunione");
assert.equal(noteTitle({ title: "", body: "\n\n- [ ] chiamare Mario\n" }), "chiamare Mario");
assert.equal(noteTitle({ title: "", body: "" }), "Senza titolo");
assert.equal(snippet("# T\n- [ ] **uno**\n```\ncodice\n```\ndue\n> - [x] tre"), "uno due tre");

// Search: every word, accents ignored, tags with #.
const n = (p: Partial<NoteItem>): NoteItem => ({ ...emptyNote(), body: "", id: Math.random().toString(), updatedAt: "2026-11-20T10:00:00Z", ...p });
const a = n({ title: "Perché il backup", tags: ["Cliente"], body: "verificare dump" });
assert.ok(matches(a, "perche dump"));
assert.ok(matches(a, "#cliente"));
assert.ok(!matches(a, "perche restore"));

// List: done ones hidden (shown while searching), pinned first, then the latest.
const old = n({ title: "vecchia", updatedAt: "2026-11-01T00:00:00Z" });
const pin = n({ title: "fissata", pinned: true, updatedAt: "2026-10-01T00:00:00Z" });
const done = n({ title: "fatta", done: true, kind: "todo" });
const f = { q: "", kind: "all" as const, tag: null, showDone: false };
assert.deepEqual(filterNotes([old, a, pin, done], f).map((x) => x.title), ["fissata", "Perché il backup", "vecchia"]);
assert.deepEqual(filterNotes([old, a, pin, done], { ...f, showDone: true }).map((x) => x.title), ["fissata", "Perché il backup", "vecchia", "fatta"]);
assert.deepEqual(filterNotes([old, a, pin, done], { ...f, q: "fatta" }).map((x) => x.title), ["fatta"]);
assert.deepEqual(filterNotes([old, a, pin, done], { ...f, kind: "todo", showDone: true }).map((x) => x.title), ["fatta"]);
assert.deepEqual(filterNotes([old, a, pin, done], { ...f, tag: "cliente" }).map((x) => x.title), ["Perché il backup"]);
// Completate: at the end, the latest done first (old ones without doneAt: their last change); the hidden ones counted.
{
  const d1 = n({ title: "fatta ieri", done: true, doneAt: "2026-11-22T09:00:00Z", updatedAt: "2026-11-23T10:00:00Z" });
  const d2 = n({ title: "fatta oggi", done: true, doneAt: "2026-11-23T09:00:00Z", updatedAt: "2026-11-23T09:00:00Z" });
  const d3 = n({ title: "vecchia fatta", done: true, updatedAt: "2026-11-01T00:00:00Z" });
  assert.deepEqual(filterNotes([d3, d1, old, d2], { ...f, showDone: true }).map((x) => x.title), ["vecchia", "fatta oggi", "fatta ieri", "vecchia fatta"]);
  assert.equal(hiddenDone([d3, d1, old, d2], f), 3);
  assert.equal(hiddenDone([d3, d1, old, d2], { ...f, showDone: true }), 0);
  assert.equal(hiddenDone([d3, d1, old, d2], { ...f, q: "fatta" }), 0);
}

// Tags.
assert.deepEqual(parseTags("#cliente, ufficio  cliente"), ["cliente", "ufficio"]);
assert.deepEqual(allTags([n({ tags: ["b", "A"] }), n({ tags: ["a"] })]), ["A", "b"]);
assert.deepEqual(tagCounts([n({ tags: ["b", "A"] }), n({ tags: ["a"] })]), [{ tag: "A", count: 2 }, { tag: "b", count: 1 }]);
// Chips in one row: all when they fit, else as many as leave room for «+N».
assert.equal(fitCount([50, 50, 50], 200, 4, 30), 3);
assert.equal(fitCount([50, 50, 50, 50], 200, 4, 30), 3);
assert.equal(fitCount([50, 50, 50, 50], 180, 4, 30), 2);
assert.equal(fitCount([50, 50, 50, 50], 120, 4, 30), 1);
assert.equal(fitCount([300], 200, 4, 30), 0);
assert.equal(fitCount([], 200, 4, 30), 0);

// Reminder times: local input and back; «Rimanda» to tomorrow at 9.
const iso = fromLocalInput("2026-11-21T09:30")!;
assert.equal(toLocalInput(iso), "2026-11-21T09:30");
assert.equal(fromLocalInput(""), null);
const t = new Date(snoozeTime("tomorrow", new Date(2026, 10, 20, 22, 15)));
assert.deepEqual([t.getDate(), t.getHours(), t.getMinutes()], [21, 9, 0]);
assert.equal(new Date(snoozeTime("10m", new Date(2026, 10, 20, 23, 55))).getDate(), 21);

// A new meeting starts from the template, a to-do from a task.
assert.ok(emptyNote("meeting").body.includes("## Decisioni"));
assert.equal(taskCount(emptyNote("todo").body).all, 1);

// Words, characters, reading minutes.
assert.deepEqual(wordStats("# Titolo\n- [ ] l'albero **verde** 42"), { words: 4, chars: 36, minutes: 1 });
assert.deepEqual(wordStats(""), { words: 0, chars: 0, minutes: 0 });
assert.equal(wordStats("parola ".repeat(201)).minutes, 2);

// [[nome]]: same title, case and spaces ignored; the latest among namesakes.
{
  const x1 = n({ title: "Progetto Alfa", updatedAt: "2026-11-01T00:00:00Z" });
  const x2 = n({ title: "progetto alfa", updatedAt: "2026-11-10T00:00:00Z" });
  const x3 = n({ title: "", body: "Spesa\nlatte" });
  assert.equal(findNoteByTitle([x1, x2, x3], " PROGETTO ALFA "), x2);
  assert.equal(findNoteByTitle([x1, x2, x3], "spesa"), x3);
  assert.equal(findNoteByTitle([x1, x2, x3], "beta"), null);
  assert.equal(findNoteByTitle([x1], ""), null);
}

// Editing Markdown: commands on the state.
const st = (doc: string, ...ranges: [number, number?][]) => EditorState.create({ doc, extensions: EditorState.allowMultipleSelections.of(true), selection: EditorSelection.create(ranges.map(([a, h]) => EditorSelection.range(a, h ?? a))) });
const after = (s: EditorState, spec: Parameters<EditorState["update"]>[0]) => s.update(spec).state;
{
  // ⌘B on a selection, again to take it off; marks just around the selection count too.
  let s = after(st("uno due", [0, 3]), toggleMark(st("uno due", [0, 3]), "**"));
  assert.equal(s.doc.toString(), "**uno** due");
  assert.equal(s.sliceDoc(s.selection.main.from, s.selection.main.to), "uno");
  s = after(s, toggleMark(s, "**"));
  assert.equal(s.doc.toString(), "uno due");
  s = st("**uno** due", [0, 7]);
  assert.equal(after(s, toggleMark(s, "**")).doc.toString(), "uno due");
  // No selection: marks with the cursor between them; twice, they go.
  s = st("a ", [2]);
  s = after(s, toggleMark(s, "*"));
  assert.equal(s.doc.toString(), "a **");
  assert.equal(s.selection.main.head, 3);
  s = after(s, toggleMark(s, "*"));
  assert.equal(s.doc.toString(), "a ");
  // Italic doesn't take a bold for italic; several cursors.
  s = st("**uno**", [0, 7]);
  assert.equal(after(s, toggleMark(s, "*")).doc.toString(), "***uno***");
  s = st("uno due", [0, 3], [4, 7]);
  assert.equal(after(s, toggleMark(s, "*")).doc.toString(), "*uno* *due*");
}
{
  // ⌘⏎: plain line, list item, box (both ways), indent kept, several lines.
  const t = (doc: string, ...r: [number, number?][]) => after(st(doc, ...r), toggleTaskLines(st(doc, ...r))).doc.toString();
  assert.equal(t("latte", [0]), "- [ ] latte");
  assert.equal(t("  - latte", [3]), "  - [ ] latte");
  assert.equal(t("- [ ] latte", [0]), "- [x] latte");
  assert.equal(t("1. [X] latte", [0]), "1. [ ] latte");
  assert.equal(t("a\n- b\n- [ ] c", [0, 10]), "- [ ] a\n- [ ] b\n- [x] c");
  const s = after(st("", [0]), toggleTaskLines(st("", [0])));
  assert.equal(s.selection.main.head, 6);
  // Tab indents only list items.
  assert.ok(onListItem(st("- uno", [2])));
  assert.ok(!onListItem(st("uno", [2])));
}
{
  // A URL pasted on a selection: a link; nothing selected, the normal paste.
  assert.ok(isUrl(" https://example.com/a?b=1 ") && !isUrl("vedi https://x.it") && !isUrl("ftp://x"));
  const s = st("vedi qui", [5, 8]);
  assert.equal(after(s, linkSelection(s, "https://x.it")!).doc.toString(), "vedi [qui](https://x.it)");
  assert.equal(linkSelection(st("vedi", [2]), "https://x.it"), null);
}
{
  // [[: the titles suggested from after the brackets.
  const src = wikiSource(() => ["Progetto Alfa", "Spesa", "Spesa"]);
  const s = st("vedi [[pro", [10]);
  const r = src(new CompletionContext(s, 10, false)) as { from: number; options: { label: string }[] };
  assert.equal(r.from, 7);
  assert.deepEqual(r.options.map((o) => o.label), ["Progetto Alfa", "Spesa"]);
  assert.equal(src(new CompletionContext(st("vedi [pro", [9]), 9, false)), null);
}

console.log("notes: ok");

// Scroll of «Affiancato»: editor line → preview top between the blocks, clamped at the ends.
{
  const { interpolate } = await import("../../src/lib/scrollSync.ts");
  const pts = [
    { from: 0, to: 0 },
    { from: 10, to: 200 },
    { from: 20, to: 300 },
  ];
  assert.equal(interpolate(pts, 5), 100);
  assert.equal(interpolate(pts, 15), 250);
  assert.equal(interpolate(pts, 99), 300);
  assert.equal(interpolate(pts, -1), 0);
  assert.equal(interpolate([], 3), 0);
}
