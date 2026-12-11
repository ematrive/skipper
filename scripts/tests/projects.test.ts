// Tests of the «Multitasking» page logic: node --experimental-strip-types scripts/tests/projects.test.ts
import assert from "node:assert/strict";
import { ago, cardOrder, claudeState, orphanSessions, projectOfSession, projectTmux, emptyProject, inside, sessionsOf, slug, suggestFolders, suggestServers, wantsClaude, workOf, type DevStatus } from "../../src/lib/projects.ts";

assert.equal(slug("Acme Guarnizioni"), "acme-guarnizioni");
assert.equal(slug(" Città & Co. "), "citta-co");
assert.equal(slug("!!!"), "progetto");
assert.equal(projectTmux({ name: "Acme" }), "progetto-acme");

assert.ok(inside("/home/m/p/acme", "/home/m/p/acme"));
assert.ok(inside("/home/m/p/acme/src", "/home/m/p/acme"));
assert.ok(!inside("/home/m/p/acme-old", "/home/m/p/acme"));
assert.ok(!inside("/x", ""));

const acme = { ...emptyProject(), id: "a", name: "Acme", devPath: "~/projects/sinlog-v4/sinlog-acme" };
const globex = { ...emptyProject(), id: "s", name: "Globex", devPath: "~/projects/sinlog-v5/sinlog-globex" };
const st: DevStatus = {
  now: 1000,
  tmux: true,
  panes: [
    { session: "cliente-acme", attached: 0, activity: 900, pid: 1, path: "/home/m/projects/sinlog-v4/sinlog-acme", command: "claude" },
    { session: "cliente-acme", attached: 1, activity: 950, pid: 2, path: "/home/m", command: "bash" },
    { session: "lavoro", attached: 0, activity: 990, pid: 3, path: "/home/m/projects/sinlog-v5/sinlog-globex/app", command: "bash" },
    { session: "altro", attached: 0, activity: 10, pid: 4, path: "/tmp", command: "bash" },
    { session: "sinlog", attached: 1, activity: 5, pid: 5, path: "/home/m/projects/sinlog-v5/sinlog-globex", command: "claude" },
    { session: "sinlog", attached: 1, activity: 5, pid: 6, path: "/home/m/projects/sinlog-v6/core", command: "claude" },
  ],
  claude: [
    { pid: 10, elapsed: 600, cwd: "/home/m/projects/sinlog-v4/sinlog-acme", session: "cliente-acme", lastActivity: 980 },
    { pid: 11, elapsed: 60, cwd: "/home/m/projects/sinlog-v5/sinlog-globex", session: null, lastActivity: 100 },
    { pid: 12, elapsed: 60, cwd: "/home/m/projects/sinlog-v5/sinlog-globex", session: "sinlog", lastActivity: 990 },
  ],
  repos: [
    { path: acme.devPath, abs: "/home/m/projects/sinlog-v4/sinlog-acme", exists: true, branch: "main", changes: 2 },
    { path: globex.devPath, abs: "/home/m/projects/sinlog-v5/sinlog-globex", exists: true, branch: "fix", changes: 0 },
  ],
};

// Claude Code is started with the project's terminal in a session not there yet or at its prompt,
// never where it already runs, where something else runs, or before the server has been read.
assert.equal(wantsClaude("progetto-nuovo", st), true);
assert.equal(wantsClaude("lavoro", st), true);
assert.equal(wantsClaude("cliente-acme", st), false);
assert.equal(wantsClaude("altro", { ...st, panes: [{ ...st.panes[3], command: "vim" }] }), false);
assert.equal(wantsClaude("altro", { ...st, panes: [{ ...st.panes[3], command: "-zsh" }] }), true);
assert.equal(wantsClaude("progetto-nuovo", null), false);

// Sessions grouped, most recent first, with their Claude Code.
const ss = sessionsOf(st);
assert.deepEqual(ss.map((s) => s.name), ["lavoro", "cliente-acme", "altro", "sinlog"]);
const sAcme = ss.find((s) => s.name === "cliente-acme")!;
assert.ok(sAcme.attached);
assert.equal(sAcme.claude.length, 1);
assert.equal(sAcme.paths.length, 2);

// By name (also the name before the rename, «cliente-acme»), by folder, or nobody's.
assert.equal(projectOfSession(sAcme, [acme, globex], st)?.id, "a");
assert.equal(projectOfSession(ss[0], [acme, globex], st)?.id, "s", "a pane in the customer's folder");
assert.equal(projectOfSession(ss[2], [acme, globex], st), null);
assert.equal(projectOfSession(ss[3], [acme, globex], st), null, "a session over several projects is nobody's");
assert.equal(projectOfSession({ name: "progetto-acme", attached: false, activity: 0, paths: ["/tmp"], claude: [] }, [acme, globex], st)?.id, "a");
assert.deepEqual(orphanSessions([acme, globex], st).map((s) => s.name), ["altro", "sinlog"]);

// Cards: Claude Code at work first, then sessions open, then marked as in progress, then by name.
const core = { ...emptyProject(), id: "c", name: "Core", kind: "libreria", devPath: "~/projects/core" };
const lib = { ...emptyProject(), id: "l", name: "Alib", active: true };
assert.deepEqual(cardOrder([core, lib, globex, acme], st, 1000).map((c) => c.id), ["a", "s", "l", "c"]);

// A customer's work: its sessions, and Claude Code in its folder even outside tmux.
const w = workOf(globex, [acme, globex], st);
assert.deepEqual(w.sessions.map((s) => s.name), ["lavoro"]);
assert.deepEqual(w.claude.map((c) => c.pid), [11, 12], "its Claude Code also in a shared session, never that session");
assert.deepEqual(workOf(acme, [acme, globex], st).claude.map((c) => c.pid), [10]);
assert.deepEqual(workOf(acme, [acme], null), { sessions: [], claude: [] });

assert.deepEqual(claudeState(st.claude[0], 1000), { busy: true, label: "al lavoro" });
assert.equal(claudeState(st.claude[1], 1000).label, "fermo da 15 min");
assert.deepEqual(claudeState({ ...st.claude[1], cpu: 5 }, 1000), { busy: true, label: "al lavoro" }, "a long command: nothing written, but running");
assert.equal(claudeState({ ...st.claude[1], cpu: 2 }, 1000).busy, false);
assert.equal(claudeState({ pid: 1, elapsed: 9, cwd: "/", session: null, lastActivity: 940, cpu: 0 }, 1000).busy, false, "finished a minute ago, CPU still: not at work");
assert.equal(claudeState({ pid: 1, elapsed: 9, cwd: "/", session: null, lastActivity: 960 }, 1000).busy, true, "CPU not read: the last write decides");
assert.equal(claudeState({ ...st.claude[1], lastActivity: null }, 1000).label, "aperto da 1 min");
assert.equal(ago(7200), "2 h");
assert.equal(ago(200000), "2 g");

const servers = [{ id: "1", name: "sinlog-acme" }, { id: "2", name: "gw-acme" }, { id: "3", name: "acmeville" }, { id: "4", name: "globex prod" }];
assert.deepEqual(suggestServers("Acme", servers).map((s) => s.id), ["1", "2", "3"]);
assert.deepEqual(suggestServers("a", servers), []);
assert.deepEqual(suggestFolders("Acme", ["~/projects/sinlog-v4/sinlog-acme", "~/projects/acme-tools", "~/projects/sinlog-v4/sinlog-acmex"]), ["~/projects/sinlog-v4/sinlog-acme", "~/projects/acme-tools"]);
