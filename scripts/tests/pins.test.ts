// Tests of the «Fissati»: node --experimental-strip-types scripts/tests/pins.test.ts
import assert from "node:assert/strict";
import { alivePins, MAX_PINS, movePin, togglePin } from "../../src/lib/pins.ts";

// A pin whose target is gone is not shown; duplicates count once; never more than MAX_PINS.
const exists = (id: string) => id !== "gone";
assert.deepEqual(alivePins(["a", "gone", "b", "a"], exists), ["a", "b"]);
assert.equal(alivePins(["1", "2", "3", "4", "5", "6"], exists).length, MAX_PINS);

// Toggle: added at the end, removed, nothing added when full.
assert.deepEqual(togglePin(["a"], "b"), ["a", "b"]);
assert.deepEqual(togglePin(["a", "b"], "a"), ["b"]);
assert.deepEqual(togglePin(["1", "2", "3", "4", "5"], "6"), ["1", "2", "3", "4", "5"]);
assert.deepEqual(togglePin(["1", "2", "3", "4", "5"], "3"), ["1", "2", "4", "5"]);

// Dragging, both directions; unknown ids leave the order as it is.
assert.deepEqual(movePin(["a", "b", "c"], "a", "c"), ["b", "c", "a"]);
assert.deepEqual(movePin(["a", "b", "c"], "c", "a"), ["c", "a", "b"]);
assert.deepEqual(movePin(["a", "b", "c"], "x", "a"), ["a", "b", "c"]);
const before = ["a", "b"];
movePin(before, "a", "b");
assert.deepEqual(before, ["a", "b"]);

console.log("pins: ok");
