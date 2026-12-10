// The thresholds of Host / Questo Mac / dashboard charts (src/lib/thresholds.ts) are the ones the backend judges with
// (src-tauri/src/sinlog/health.rs): node --experimental-strip-types scripts/tests/thresholds.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { LIMITS, above, below, memFreePct } from "../../src/lib/thresholds.ts";

const rs = readFileSync(new URL("../../src-tauri/src/sinlog/health.rs", import.meta.url), "utf8");
const pair = (name: string) => {
  const m = rs.match(new RegExp(`pub const ${name}: \\(\\w+, \\w+\\) = \\(([\\d.]+), ([\\d.]+)\\);`));
  assert.ok(m, `costante ${name} non trovata in health.rs`);
  return { warn: Number(m[1]), bad: Number(m[2]) };
};

assert.deepEqual(pair("DISK_PCT"), LIMITS.diskPct);
assert.deepEqual(pair("LOAD_PER_CPU"), LIMITS.loadPerCpu);
assert.deepEqual(pair("MEM_FREE_PCT"), LIMITS.memFreePct);
assert.deepEqual(pair("CERT_DAYS"), LIMITS.certDays);
assert.deepEqual(pair("REDIS_MEM_PCT"), LIMITS.redisMemPct);

// Strict comparisons, as in health.rs.
assert.equal(above(85, LIMITS.diskPct), undefined);
assert.equal(above(86, LIMITS.diskPct), "warn");
assert.equal(above(91, LIMITS.diskPct), "bad");
assert.equal(below(15, LIMITS.memFreePct), undefined);
assert.equal(below(14, LIMITS.memFreePct), "warn");
assert.equal(below(4, LIMITS.memFreePct), "bad");
assert.equal(below(-1, LIMITS.certDays), "bad");
assert.equal(memFreePct(149, 1000), 14);
assert.equal(memFreePct(5, 0), 100);
console.log("thresholds: ok");
