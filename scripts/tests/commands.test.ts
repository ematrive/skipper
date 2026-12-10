// The commands called by the frontend exist in the backend: every `invoke("name", …)` and
// `startJob("name", …)` of src/ must be registered in `generate_handler!` (src-tauri/src/lib.rs).
// A command renamed or removed in Rust is otherwise found only when someone clicks the button.
//   node --experimental-strip-types scripts/tests/commands.test.ts
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

function files(dir: string, ext: RegExp): string[] {
  return readdirSync(dir, { withFileTypes: true, recursive: true })
    .filter((e) => e.isFile() && ext.test(e.name))
    .map((e) => path.join(e.parentPath, e.name));
}

/** Names registered in `generate_handler![…]` (the last segment of each path). */
export function registered(lib: string): Set<string> {
  const block = lib.match(/generate_handler!\[([\s\S]*?)\]/)?.[1];
  assert.ok(block, "generate_handler! non trovato in lib.rs");
  return new Set(block.split(",").map((p) => p.replace(/\/\/.*$/gm, "").trim().split("::").pop()!).filter(Boolean));
}

/** String literals in the first argument of each call to `fns` (generics like `invoke<Foo<Bar>>(` skipped). */
export function called(src: string, fns: string[]): string[] {
  const out: string[] = [];
  const re = new RegExp(`\\b(?:${fns.join("|")})\\s*(?=[<(])`, "g");
  for (let m; (m = re.exec(src)); ) {
    let i = re.lastIndex;
    if (src[i] === "<") {
      for (let depth = 0; i < src.length; i++) {
        if (src[i] === "<") depth++;
        else if (src[i] === ">" && --depth === 0) break;
      }
      i++;
    }
    if (src[i] !== "(") continue;
    // The first argument: up to a comma or the closing parenthesis at depth 0.
    let depth = 0;
    let j = i + 1;
    for (; j < src.length; j++) {
      const c = src[j];
      if (c === "(" || c === "[" || c === "{") depth++;
      else if (c === ")" || c === "]" || c === "}") {
        if (depth-- === 0) break;
      } else if (c === "," && depth === 0) break;
    }
    // Literals compared (`kind === "quick" ? …`) are not command names.
    const arg = src.slice(i + 1, j).replace(/[!=]==?\s*["'`][^"'`]*["'`]/g, "");
    for (const lit of arg.matchAll(/["'`]([a-z][a-z0-9_]*)["'`]/g)) out.push(lit[1]);
  }
  return out;
}

// The parser itself.
assert.deepEqual([...registered("x.invoke_handler(tauri::generate_handler![\n  commands::a_b,\n  // c\n  team::update::c,\n])")], ["a_b", "c"]);
assert.deepEqual(called(`invoke<Record<string, X[]>>("one", { a }); invoke("two"); startJob(k === "q" ? "three" : "four", t); invoke(cmd, {})`, ["invoke", "startJob"]), ["one", "two", "three", "four"]);

const commands = registered(readFileSync(path.join(root, "src-tauri/src/lib.rs"), "utf8"));
assert.ok(commands.size > 300, `solo ${commands.size} comandi registrati: il parser di generate_handler! va rivisto`);

const missing: string[] = [];
let calls = 0;
for (const f of files(path.join(root, "src"), /\.tsx?$/)) {
  for (const name of called(readFileSync(f, "utf8"), ["invoke", "startJob"])) {
    calls++;
    if (!commands.has(name)) missing.push(`${path.relative(root, f)}: ${name}`);
  }
}
assert.ok(calls > 300, `solo ${calls} chiamate trovate: il parser di invoke va rivisto`);
assert.deepEqual(missing, [], `comandi chiamati dal frontend ma non registrati in generate_handler!:\n${missing.join("\n")}`);
console.log(`commands: ok (${calls} chiamate, ${commands.size} comandi registrati)`);
