// Tests of curl ↔ request (API tool): node --experimental-strip-types scripts/tests/apiCurl.test.ts
import assert from "node:assert/strict";
import { parseCurl, shellWords, toCurl } from "../../src/features/api/curl.ts";

const base = {
  name: "x", parentId: null, sort: 0, method: "GET", url: "", params: [], headers: [], body: { type: "none" as const },
  auth: { type: "inherit" as const }, via: "auto" as const, timeoutMs: null, followRedirects: true, tlsInsecure: false,
};

assert.deepEqual(shellWords(`curl 'a b' "c \\"d\\"" $'e\\nf' g\\ h \\\n  -X`), ["curl", "a b", 'c "d"', "e\nf", "g h", "-X"]);

// Chrome «Copy as cURL».
let r = parseCurl(`curl 'https://api.test/v1/items?page=2&q=a%20b' \\
  -H 'accept: application/json' \\
  -H 'authorization: Bearer abc.def' \\
  -H 'content-type: application/json' \\
  --data-raw '{"name":"x"}' \\
  --compressed`, base);
assert.equal(r.method, "POST");
assert.equal(r.url, "https://api.test/v1/items");
assert.deepEqual(r.params.map((p) => [p.key, p.value]), [["page", "2"], ["q", "a b"]]);
assert.deepEqual(r.body, { type: "json", text: '{"name":"x"}' });
assert.deepEqual(r.auth, { type: "bearer", token: "abc.def", prefix: "" });
assert.deepEqual(r.headers.map((h) => h.key), ["accept"]);
assert.ok(!parseCurl(`curl -H 'Accept-Encoding: gzip, br' http://h/`, base).headers.length, "Accept-Encoding dropped");

r = parseCurl(`curl -X PUT -u admin:secret -d a=1 -d 'b=x y' -k http://localhost:8080/x`, base);
assert.equal(r.method, "PUT");
assert.deepEqual(r.auth, { type: "basic", username: "admin", password: "secret" });
assert.equal(r.body.type, "form");
assert.equal(r.tlsInsecure, true);

r = parseCurl(`curl -F file=@/tmp/a.png -F note=ciao https://x.test/up`, base);
assert.equal(r.method, "POST");
assert.deepEqual(r.body, { type: "multipart", fields: [{ key: "file", value: "/tmp/a.png", enabled: true, file: true }, { key: "note", value: "ciao", enabled: true }] });

r = parseCurl(`curl -G --data-urlencode 'q=a b' https://x.test/s`, base);
assert.equal(r.method, "GET");
assert.deepEqual(r.params.map((p) => [p.key, p.value]), [["q", "a b"]]);

assert.throws(() => parseCurl("wget x", base));

// And back.
const out = toCurl({ method: "POST", url: "https://x.test/a?b=1", params: [], headers: [{ key: "Accept", value: "application/json", enabled: true }], body: { type: "json", text: `{"it's":1}` }, auth: { type: "bearer", token: "{{token}}", prefix: "" }, via: "auto", timeoutMs: null, followRedirects: false, tlsInsecure: false });
assert.equal(out, `curl 'https://x.test/a?b=1' \\\n  -H 'Accept: application/json' \\\n  -H 'Authorization: Bearer {{token}}' \\\n  -H 'Content-Type: application/json' \\\n  --data-raw '{"it'\\''s":1}'`);
const back = parseCurl(out, base);
assert.equal(back.method, "POST");
assert.deepEqual(back.body, { type: "json", text: `{"it's":1}` });
assert.equal(toCurl({ ...back, url: "http://h/x", body: { type: "none" }, method: "DELETE", headers: [], auth: { type: "none" }, followRedirects: false }), "curl -X DELETE http://h/x");
console.log("apiCurl: ok");
