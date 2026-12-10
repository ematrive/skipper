// Tests of «in corso / finito» in the terminal tabs: node --experimental-strip-types scripts/tests/activity.test.ts
import assert from "node:assert/strict";
import { createActivity, noteKey, noteOutput, noteProgram, parseTitle, tick } from "../../src/features/terminal/activity.ts";

// Output for 3 s (a spinner every 100 ms): busy after 2 s, done 1.5 s after it stops.
{
  const a = createActivity();
  let became = -1;
  for (let t = 0; t <= 3000; t += 100) if (noteOutput(a, t)) became = t;
  assert.equal(became, 2000);
  assert.equal(tick(a, 4000), null);
  assert.equal(tick(a, 4600), "done");
  assert.equal(a.ran, 3000);
  assert.equal(a.busy, false);
  assert.equal(tick(a, 5000), null);
}
// A lone burst (tmux clock, a short ls): never busy.
{
  const a = createActivity();
  for (let t = 0; t <= 300; t += 50) assert.equal(noteOutput(a, t), false);
  assert.equal(tick(a, 2000), "quiet");
}
// Typing: the echo does not count, even for a long time.
{
  const a = createActivity();
  for (let t = 0; t <= 5000; t += 150) {
    noteKey(a, t);
    assert.equal(noteOutput(a, t + 20), false);
  }
  assert.equal(a.busy, false);
}
// Gaps shorter than the quiet time keep one stretch; a longer gap starts again.
{
  const a = createActivity();
  noteOutput(a, 0);
  noteOutput(a, 1200);
  assert.equal(noteOutput(a, 2100), true);
  const b = createActivity();
  noteOutput(b, 0);
  noteOutput(b, 1600 + 100);
  assert.equal(noteOutput(b, 2100), false);
}

// Claude Code says it is working (title «◐ …»): busy at once, even with no output; the guess is off
// meanwhile; «✳ …» ends it with the time it worked, whatever its length.
{
  const a = createActivity();
  assert.equal(noteProgram(a, "busy", 1000), "busy");
  assert.equal(noteProgram(a, "busy", 1100), null);
  for (let t = 1000; t <= 5000; t += 100) assert.equal(noteOutput(a, t), false);
  assert.equal(tick(a, 9000), null);
  assert.equal(noteProgram(a, "idle", 2500), "done");
  assert.equal(a.ran, 1500);
  assert.equal(tick(a, 9000), null);
  assert.equal(noteProgram(a, "idle", 3000), null);
  // The program ends while working (Ctrl-C, its title gone): done as well.
  noteProgram(a, "busy", 4000);
  assert.equal(noteProgram(a, null, 4200), "done");
  // Back to the guess from the output.
  for (let t = 5000; t <= 7000; t += 100) noteOutput(a, t);
  assert.equal(a.busy, true);
}
// Titles: Claude Code's glyphs, a shell's title, tmux «tmux:<session>:<title>».
{
  assert.deepEqual(parseTitle("◐ Saluto in italiano", false), { session: undefined, title: "◐ Saluto in italiano", state: "busy" });
  assert.equal(parseTitle("✳ Claude Code", false).state, "idle");
  assert.equal(parseTitle("⠂ Claude Code", false).state, "busy");
  assert.equal(parseTitle("mario@web01: ~", false).state, null);
  assert.deepEqual(parseTitle("tmux:deploy:◓ Fix: test", true), { session: "deploy", title: "◓ Fix: test", state: "busy" });
  assert.deepEqual(parseTitle("tmux:deploy:", true), { session: "deploy", title: "", state: null });
  // Outside tmux nothing is split, inside a title not from tmux is left as it is.
  assert.equal(parseTitle("tmux:deploy:x", false).session, undefined);
  assert.equal(parseTitle("web01: ~", true).session, undefined);
}
console.log("activity ok");
