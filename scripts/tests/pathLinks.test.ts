// Tests of the paths ⌘clic opens in the terminal: node --experimental-strip-types scripts/tests/pathLinks.test.ts
import assert from "node:assert/strict";
import { findPaths, pathAt } from "../../src/features/terminal/pathLinks.ts";

const paths = (s: string) => findPaths(s).map((p) => (p.line ? `${p.path}:${p.line}` : p.path));

assert.deepEqual(paths("PHP Fatal error: Uncaught Exception in /var/www/app/x.php:123"), ["/var/www/app/x.php:123"]);
assert.deepEqual(paths("#0 /var/www/app/vendor/a/B.php(45): foo()"), ["/var/www/app/vendor/a/B.php:45"]);
assert.deepEqual(paths("Parse error: syntax error in /srv/a.php on line 12"), ["/srv/a.php:12"]);
assert.deepEqual(paths("src/main.ts:10:5 - error TS2322"), ["src/main.ts:10"]);
assert.deepEqual(paths("vedi ~/.bashrc e ./deploy.sh."), ["~/.bashrc", "./deploy.sh"]);
assert.deepEqual(paths("-rw-r--r-- 1 root root 220 Nov 13 10:00 laravel.log"), ["laravel.log"]);
assert.deepEqual(paths("cd /etc/nginx/sites-enabled/"), ["/etc/nginx/sites-enabled/"]);
// Not paths: URLs, dates, fractions, a lone slash, scp targets.
assert.deepEqual(paths("https://example.com/a/b.php e http://x.it/y"), []);
assert.deepEqual(paths("2026/11/13 1/2 / 10:00"), []);
assert.deepEqual(paths("user@host:/srv/app"), []);
assert.deepEqual(paths("readme senza estensione"), []);
// Column lookup.
const line = "error in /srv/a.php:3 qui";
assert.equal(pathAt(line, 12)?.path, "/srv/a.php");
assert.equal(pathAt(line, 12)?.line, 3);
assert.equal(pathAt(line, 2), undefined);
console.log("pathLinks ok");
