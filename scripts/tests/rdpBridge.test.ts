// Tests of the RDP bridge with a fake engine: node --experimental-strip-types scripts/tests/rdpBridge.test.ts
import assert from "node:assert/strict";
import { rdpBridge } from "../../src/features/desktop/rdpClipboard.ts";

const applied: string[][] = [];
class DeviceEvent {
  d: string;
  constructor(d: string) { this.d = d; }
  static keyPressed(sc: number) { return new DeviceEvent(`+${sc.toString(16)}`); }
  static keyReleased(sc: number) { return new DeviceEvent(`-${sc.toString(16)}`); }
  static mouseMove(x: number, y: number) { return new DeviceEvent(`m${x},${y}`); }
}
class InputTransaction { evs: string[] = []; addEvent(e: DeviceEvent) { this.evs.push(e.d); } }
const pasted: unknown[] = [];
const session = { applyInputs: (t: InputTransaction) => applied.push(t.evs), releaseAllInputs: () => applied.push(["release"]), onClipboardPaste: async (d: unknown) => void pasted.push(d) };
let remoteCb: ((d: unknown) => void) | null = null;
let forceCb: (() => void) | null = null;
class SessionBuilder {
  username(_: string) { return this; }
  remoteClipboardChangedCallback(cb: (d: unknown) => void) { remoteCb = cb; return this; }
  forceClipboardUpdateCallback(cb: () => void) { forceCb = cb; return this; }
  async connect() { return session; }
}
// Tauri's invoke, answered here: this Mac's clipboard.
const mac = { stamp: 1, files: [] as string[], text: "" };
(globalThis as Record<string, unknown>).window ??= {
  isSecureContext: false,
  __TAURI_INTERNALS__: {
    invoke: async (cmd: string) =>
      cmd === "desktop_clipboard_stamp" ? mac.stamp : cmd === "desktop_clipboard_files" ? mac.files : cmd === "plugin:clipboard-manager|read_text" ? mac.text : Promise.reject(new Error(cmd)),
  },
};
(globalThis as Record<string, unknown>).navigator ??= {};
class ClipboardData {
  items: string[] = [];
  addText(_t: string, v: string) { this.items.push(v); }
  isEmpty() { return this.items.length === 0; }
}
const Backend = { DeviceEvent, InputTransaction, SessionBuilder, ClipboardData, DesktopSize: class {} };

const log: string[] = [];
const br = rdpBridge(Backend as never, () => false, (s) => log.push(s));
const B = br.backend as unknown as typeof Backend;

// The component builds and connects its session through the wrapped module: the bridge gets it.
const b = new (B.SessionBuilder as unknown as new () => SessionBuilder)();
b.username("x");
let origCalled = 0;
b.remoteClipboardChangedCallback(() => origCalled++);
assert.ok(remoteCb, "callback registered on the real builder");
assert.equal(br.connected, false);
assert.equal(await b.connect(), session);
assert.equal(br.connected, true);

// The PC copied something unknown: the component's own callback still runs.
remoteCb!({ items: () => [] });
assert.equal(origCalled, 1);

// Keys and mouse pass untouched (⌘ stays the Windows key).
const tx = (evs: DeviceEvent[]) => { const t = new B.InputTransaction(); evs.forEach((e) => t.addEvent(e)); session.applyInputs(t); };
tx([B.DeviceEvent.keyPressed(0xe05b), B.DeviceEvent.mouseMove(1, 2)]);
assert.deepEqual(applied, [["+e05b", "m1,2"]]);

// The Desktop window closed with Ctrl+W once the files arrived, not if the PC was used meanwhile.
applied.length = 0;
br.closeDesktop(true);
assert.deepEqual(applied, []);
br.closeDesktop(false);
assert.deepEqual(applied, [["+1d", "+11", "-11", "-1d"]]);

assert.ok(log.some((l) => l.includes("sessione RDP agganciata")));
assert.ok(log.some((l) => l.includes("appunti: aperti dal visore")));

// A component that gave up on the clipboard (no secure context): the bridge opens it itself.
remoteCb = null;
forceCb = null;
const br2 = rdpBridge(Backend as never, () => false, (s) => log.push(s));
await new ((br2.backend as unknown as typeof Backend).SessionBuilder as unknown as new () => SessionBuilder)().connect();
assert.ok(remoteCb && forceCb, "callbacks registered by the bridge");
assert.ok(log.some((l) => l.includes("li apre Skipper")));
// Files copied in the Finder go to the PC's clipboard as files (once); a later text replaces them.
const sent: string[][] = [];
let replacedCalls = 0;
const br3 = rdpBridge(Backend as never, () => false, (s) => log.push(s), { fromMac: async (p) => void sent.push(p), replaced: () => (replacedCalls++, true) });
forceCb = null;
await new ((br3.backend as unknown as typeof Backend).SessionBuilder as unknown as new () => SessionBuilder)().connect();
pasted.length = 0;
mac.stamp = 5;
mac.files = ["/Users/me/Documenti/offerta.pdf"];
mac.text = "offerta.pdf";
// Before the clipboard channel is ready nothing is sent: it waits for the PC's first request.
await br3.toPc("test");
assert.deepEqual(sent, []);
assert.ok(log.some((l) => l.includes("aspetto che il canale")));
forceCb!();
await new Promise((r) => setTimeout(r, 600));
assert.deepEqual(sent, [["/Users/me/Documenti/offerta.pdf"]]);
assert.ok(pasted.every((d) => (d as ClipboardData).items.length === 0), "the file name is not sent as text (only the empty answer to the first request)");
await br3.toPc("test");
assert.equal(sent.length, 1, "same clipboard: not sent again");
mac.stamp = 6;
mac.files = [];
mac.text = "ciao";
await br3.toPc("test");
assert.equal(replacedCalls, 1);
assert.deepEqual((pasted.at(-1) as ClipboardData).items, ["ciao"]);

console.log("rdpBridge: ok");
process.exit(0);
