// Tests of «Seriale»: node --experimental-strip-types scripts/tests/serial.test.ts
import assert from "node:assert/strict";
import { bytesToSend, isNetwork, parseHex, shortConfig, toHex, toMessages, visible, defaultConfig, type Chunk } from "../../src/lib/serial.ts";

const enc = (s: string) => new TextEncoder().encode(s);

// Hex both ways, with the separators people write.
assert.deepEqual([...parseHex("02 41 0d")], [2, 0x41, 0x0d]);
assert.deepEqual([...parseHex("0x02,0x41")], [2, 0x41]);
assert.deepEqual([...parseHex("02410D")], [2, 0x41, 0x0d]);
assert.throws(() => parseHex("123"), /non valido/);
assert.throws(() => parseHex("zz"), /non valido/);
assert.equal(toHex(new Uint8Array([2, 0x41, 0x0d])), "02 41 0D");

// What is sent: text with its line ending, or hex as it is.
assert.deepEqual([...bytesToSend("AT", false, "crlf")], [0x41, 0x54, 0x0d, 0x0a]);
assert.deepEqual([...bytesToSend("AT", false, "none")], [0x41, 0x54]);
assert.deepEqual([...bytesToSend("01 03", true, "crlf")], [1, 3]);

// Control characters visible.
assert.equal(visible(enc("OK\r\n\x02")), "OK␍␊\\x02");

// Settings as the manuals write them; a network serial server.
assert.equal(shortConfig({ ...defaultConfig("/dev/cu.x"), baud: 115200 }), "115200 8N1");
assert.equal(shortConfig({ ...defaultConfig("/dev/cu.x"), dataBits: 7, parity: "even", flow: "rtscts" }), "9600 7E1 RTS/CTS");
assert.ok(isNetwork("10.0.0.5:4001") && !isNetwork("/dev/cu.usbmodem1") && !isNetwork("COM3"));
assert.equal(shortConfig(defaultConfig("moxa:4001")), "TCP");

// Messages: a line ends one; a pause ends one; a sending is one; chunks of one line join.
const c = (ts: number, dir: "rx" | "tx", s: string | number[]): Chunk => ({ ts, dir, bytes: typeof s === "string" ? enc(s) : new Uint8Array(s) });
const m = toMessages([c(0, "tx", "AT\r"), c(10, "rx", "O"), c(12, "rx", "K\r\nrea"), c(15, "rx", "dy"), c(500, "rx", [1, 2]), c(510, "rx", [3])], 50);
assert.deepEqual(
  m.map((x) => [x.dir, visible(x.bytes)]),
  [["tx", "AT␍"], ["rx", "OK␍␊"], ["rx", "ready"], ["rx", "\\x01\\x02\\x03"]],
);
assert.equal(m[1].ts, 10);
console.log("serial ok");
