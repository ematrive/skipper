// Prints releases/latest.json for the team archive: the app reads it to offer the update.
//   node scripts/release-manifest.mjs <version> <dmg path>
// Notes = the CHANGELOG.md sections of the last 15 released versions (newest first), so a
// colleague who skipped a few versions sees everything that changed since theirs.
import { createHash } from "node:crypto";
import { readFileSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const [version, dmg] = process.argv.slice(2);
if (!version || !dmg) {
  console.error("uso: node scripts/release-manifest.mjs <versione> <file .dmg>");
  process.exit(1);
}

const lines = readFileSync(path.join(root, "CHANGELOG.md"), "utf8").split("\n");
const notes = [];
let cur = null;
for (const l of lines) {
  const h = /^## \[(\d[^\]]*)\](?:\s*-\s*(\S+))?/.exec(l);
  if (h || l.startsWith("## [") || /^\[[^\]]+\]:\s/.test(l)) {
    if (cur) notes.push(cur);
    cur = h ? { version: h[1], date: h[2] ?? "", body: [] } : null;
    continue;
  }
  if (cur) cur.body.push(l);
}
if (cur) notes.push(cur);
if (!notes.some((n) => n.version === version)) {
  console.error(`CHANGELOG.md: nessuna sezione ## [${version}]`);
  process.exit(1);
}

const bytes = readFileSync(dmg);
const manifest = {
  version,
  file: path.basename(dmg),
  sha256: createHash("sha256").update(bytes).digest("hex"),
  size: statSync(dmg).size,
  date: new Date().toISOString().slice(0, 10),
  notes: notes.slice(0, 15).map((n) => ({ version: n.version, date: n.date, body: n.body.join("\n").trim() })),
};
process.stdout.write(JSON.stringify(manifest) + "\n");
