// Tests of «Indietro»: node --experimental-strip-types scripts/tests/backstack.test.ts
import assert from "node:assert/strict";
import { CHAIN_MS, MAX_ENTRIES, PENDING_MS, createBackstack } from "../../src/lib/backstack.ts";

const all = () => true;

// Back walks the screens in reverse, then stops.
{
  const b = createBackstack();
  let t = 0;
  for (const k of ["home", "ws:a:db", "ws:a:files", "dashboard", "ws:b:home"]) b.visit(k, (t += 1000));
  const back = () => b.back(b.snapshot().current, all, (t += 1000));
  assert.equal(back(), "dashboard");
  b.visit("dashboard", t + 10);
  assert.equal(back(), "ws:a:files");
  assert.equal(back(), "ws:a:db");
  assert.equal(back(), "home");
  assert.equal(back(), null);
  assert.equal(b.canBack(b.snapshot(), "home"), false);
}

// The same key again is not a step.
{
  const b = createBackstack();
  b.visit("home", 0);
  b.visit("home", 5000);
  assert.deepEqual(b.snapshot().stack, []);
}

// An automatic chain (view, then section) is one step.
{
  const b = createBackstack();
  b.visit("home", 0);
  b.visit("ws:a:home", 5000);
  b.visit("ws:a:files", 5000 + CHAIN_MS - 1);
  assert.deepEqual(b.snapshot().stack, ["home"]);
  assert.equal(b.snapshot().current, "ws:a:files");
}

// Screens no longer there are skipped (and dropped).
{
  const b = createBackstack();
  for (const [i, k] of ["home", "ws:gone:db", "settings"].entries()) b.visit(k, i * 1000);
  assert.equal(b.back("settings", (k) => !k.includes("gone"), 9000), "home");
  assert.deepEqual(b.snapshot().stack, []);
}

// Going back: the screens on the way do not become steps; afterwards recording resumes.
{
  const b = createBackstack();
  for (const [i, k] of ["home", "ws:a:db", "settings"].entries()) b.visit(k, i * 1000);
  assert.equal(b.back("settings", all, 10_000), "ws:a:db");
  b.visit("ws:a:home", 10_010);
  b.visit("ws:a:db", 10_020);
  assert.deepEqual(b.snapshot().stack, ["home"]);
  b.visit("dashboard", 20_000);
  assert.deepEqual(b.snapshot().stack, ["home", "ws:a:db"]);
}

// A target that redirects elsewhere stops the wait after PENDING_MS.
{
  const b = createBackstack();
  for (const [i, k] of ["home", "ws:a:docker", "settings"].entries()) b.visit(k, i * 1000);
  b.back("settings", all, 10_000);
  b.visit("ws:a:home", 10_010);
  assert.equal(b.snapshot().current, "ws:a:home");
  b.visit("dashboard", 10_000 + PENDING_MS + 1);
  assert.deepEqual(b.snapshot().stack, ["home", "ws:a:home"]);
}

// From a form (here = null) back returns to the screen under it, without popping.
{
  const b = createBackstack();
  b.visit("home", 0);
  b.visit("ws:a:db", 1000);
  assert.equal(b.canBack(b.snapshot(), null), true);
  assert.equal(b.back(null, all, 5000), "ws:a:db");
  assert.deepEqual(b.snapshot().stack, ["home"]);
  b.visit("ws:a:db", 5010);
  assert.equal(b.back("ws:a:db", all, 9000), "home");
}

// Bounded.
{
  const b = createBackstack();
  for (let i = 0; i < MAX_ENTRIES + 50; i++) b.visit(`k${i}`, i * 1000);
  assert.equal(b.snapshot().stack.length, MAX_ENTRIES);
}

// Subscribers hear about changes.
{
  const b = createBackstack();
  let n = 0;
  const un = b.subscribe(() => n++);
  b.visit("home", 0);
  b.visit("settings", 1000);
  un();
  b.visit("dashboard", 2000);
  assert.equal(n, 2);
}

console.log("backstack: ok");
