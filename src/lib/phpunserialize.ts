/**
 * Parser for PHP's serialize() format (Laravel cache, sessions, queued jobs).
 * Works on UTF-8 bytes because string lengths are byte counts.
 */

export type PhpValue =
  | { t: "null" }
  | { t: "bool"; v: boolean }
  | { t: "int"; v: string }
  | { t: "float"; v: string }
  | { t: "string"; v: string }
  | { t: "array"; entries: [PhpValue, PhpValue][] }
  | { t: "object"; cls: string; props: { name: string; visibility: "public" | "protected" | "private"; owner?: string; value: PhpValue }[] }
  | { t: "custom"; cls: string; data: string }
  | { t: "enum"; v: string }
  | { t: "ref"; v: number };

class Reader {
  pos = 0;
  b: Uint8Array;
  constructor(b: Uint8Array) {
    this.b = b;
  }
  expect(ch: string) {
    if (String.fromCharCode(this.b[this.pos]) !== ch) throw new Error(`atteso '${ch}' alla posizione ${this.pos}`);
    this.pos++;
  }
  until(ch: string): string {
    const end = this.b.indexOf(ch.charCodeAt(0), this.pos);
    if (end < 0) throw new Error(`'${ch}' mancante dopo la posizione ${this.pos}`);
    const s = new TextDecoder().decode(this.b.subarray(this.pos, end));
    this.pos = end + 1;
    return s;
  }
  bytes(n: number): string {
    if (this.pos + n > this.b.length) throw new Error("stringa troncata");
    const s = new TextDecoder().decode(this.b.subarray(this.pos, this.pos + n));
    this.pos += n;
    return s;
  }
}

function parseValue(r: Reader, depth = 0): PhpValue {
  if (depth > 200) throw new Error("annidamento eccessivo");
  const type = String.fromCharCode(r.b[r.pos]);
  r.pos++;
  switch (type) {
    case "N":
      r.expect(";");
      return { t: "null" };
    case "b":
      r.expect(":");
      return { t: "bool", v: r.until(";") === "1" };
    case "i":
      r.expect(":");
      return { t: "int", v: r.until(";") };
    case "d":
      r.expect(":");
      return { t: "float", v: r.until(";") };
    case "s": {
      r.expect(":");
      const n = Number(r.until(":"));
      r.expect('"');
      const v = r.bytes(n);
      r.expect('"');
      r.expect(";");
      return { t: "string", v };
    }
    case "a": {
      r.expect(":");
      const n = Number(r.until(":"));
      r.expect("{");
      const entries: [PhpValue, PhpValue][] = [];
      for (let i = 0; i < n; i++) entries.push([parseValue(r, depth + 1), parseValue(r, depth + 1)]);
      r.expect("}");
      return { t: "array", entries };
    }
    case "O": {
      r.expect(":");
      const cl = Number(r.until(":"));
      r.expect('"');
      const cls = r.bytes(cl);
      r.expect('"');
      r.expect(":");
      const n = Number(r.until(":"));
      r.expect("{");
      const props: Extract<PhpValue, { t: "object" }>["props"] = [];
      for (let i = 0; i < n; i++) {
        const k = parseValue(r, depth + 1);
        const value = parseValue(r, depth + 1);
        const raw = k.t === "string" || k.t === "int" ? k.v : "?";
        // "\0*\0name" = protected, "\0Class\0name" = private.
        if (raw.startsWith("\0*\0")) props.push({ name: raw.slice(3), visibility: "protected", value });
        else if (raw.startsWith("\0")) {
          const j = raw.indexOf("\0", 1);
          props.push({ name: raw.slice(j + 1), visibility: "private", owner: raw.slice(1, j), value });
        } else props.push({ name: raw, visibility: "public", value });
      }
      r.expect("}");
      return { t: "object", cls, props };
    }
    case "C": {
      r.expect(":");
      const cl = Number(r.until(":"));
      r.expect('"');
      const cls = r.bytes(cl);
      r.expect('"');
      r.expect(":");
      const n = Number(r.until(":"));
      r.expect("{");
      const data = r.bytes(n);
      r.expect("}");
      return { t: "custom", cls, data };
    }
    case "E": {
      r.expect(":");
      const n = Number(r.until(":"));
      r.expect('"');
      const v = r.bytes(n);
      r.expect('"');
      r.expect(";");
      return { t: "enum", v };
    }
    case "r":
    case "R":
      r.expect(":");
      return { t: "ref", v: Number(r.until(";")) };
    default:
      throw new Error(`tipo '${type}' sconosciuto alla posizione ${r.pos - 1}`);
  }
}

/** Parses a whole serialized value; null if the text is not PHP-serialized. */
export function phpUnserialize(text: string): PhpValue | null {
  const t = text.trim();
  if (!/^(N;|[bidsaOCE]:)/.test(t)) return null;
  try {
    const r = new Reader(new TextEncoder().encode(t));
    const v = parseValue(r);
    return r.pos === r.b.length ? v : null;
  } catch {
    return null;
  }
}

/** Values Laravel stores that cannot be decoded here (encrypted, igbinary). */
export function opaqueKind(text: string, hex?: string): string | null {
  if (hex?.startsWith("00000002")) return "igbinary (binario): non decodificabile qui";
  const t = text.trim();
  if (/^eyJpdiI6/.test(t)) return "valore cifrato da Laravel (APP_KEY): non decodificabile";
  return null;
}

/** JSON-friendly conversion (for "copy as JSON"). */
export function phpToJson(v: PhpValue): unknown {
  switch (v.t) {
    case "null":
      return null;
    case "bool":
      return v.v;
    case "int":
    case "float": {
      const n = Number(v.v);
      return Number.isSafeInteger(n) || v.t === "float" ? n : v.v;
    }
    case "string":
    case "enum":
      return v.v;
    case "array": {
      const list = v.entries.every(([k], i) => k.t === "int" && Number(k.v) === i);
      if (list) return v.entries.map(([, x]) => phpToJson(x));
      return Object.fromEntries(v.entries.map(([k, x]) => [k.t === "string" || k.t === "int" ? k.v : "?", phpToJson(x)]));
    }
    case "object":
      return { __class: v.cls, ...Object.fromEntries(v.props.map((p) => [p.name, phpToJson(p.value)])) };
    case "custom":
      return { __class: v.cls, __data: v.data };
    case "ref":
      return `#ref ${v.v}`;
  }
}
