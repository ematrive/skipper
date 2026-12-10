// Tests of the Laravel apps of a server: node --experimental-strip-types scripts/tests/laravelApps.test.ts
import assert from "node:assert/strict";
import { appNameFromPath, hasLaravel, laravelApps } from "../../src/features/laravel/apps.ts";

const res = (name: string, appPath: string | null) => ({ name, appPath }) as never;

// The default one first, then the list, then the folders of resources not listed; one per folder.
const server = { appPath: "/home/dev/sinlog/current/", apps: [{ name: "", path: "/home/dev/magazzino/current" }, { name: "Doppia", path: "/home/dev/sinlog/current" }] };
const apps = laravelApps(server, [res("db", "/home/dev/sinlog/current"), res("altro", "/var/www/altro"), res("magazzino db", "/home/dev/magazzino/current/")]);
assert.deepEqual(
  apps.map((a) => [a.name, a.path, a.label, a.resources.length]),
  [
    ["sinlog", "/home/dev/sinlog/current", "sinlog", 1],
    ["magazzino", "/home/dev/magazzino/current", "magazzino", 1],
    ["altro", "/var/www/altro", "altro (altro)", 1],
  ],
);

// Names as model.rs: `current` and `public` skipped.
assert.equal(appNameFromPath("/var/www/sinlog/public"), "sinlog");
assert.equal(appNameFromPath("/srv/app"), "app");

// The «Laravel» section: SSH and one app, also from the list only.
assert.equal(hasLaravel({ ssh: {}, appPath: null, apps: [{ name: "x", path: "/x" }] }, []), true);
assert.equal(hasLaravel({ ssh: null, appPath: "/x" }, []), false);

console.log("laravelApps ok");
