// Caddyfile: node --experimental-strip-types scripts/tests/caddy.test.ts
import assert from "node:assert/strict";
import { checkCaddy, formatCaddy } from "../../src/features/files/caddy.ts";
import { detectType } from "../../src/features/files/fileTypes.ts";

assert.equal(detectType("Caddyfile"), "caddy");
assert.equal(detectType("Caddyfile.prod"), "caddy");
assert.equal(detectType("sinlog.caddy"), "caddy");

const messy = `{
email admin@example.com
}


example.com, www.example.com{

  @api path /api/*   # le API
    reverse_proxy @api 127.0.0.1:8000 {
  header_up Host {host}
  }
  respond /ok "ciao {name}" 200


  handle_errors {
respond <<HTML
  <h1>{err.status_code}</h1>
  HTML 500
  }

}
`;
const want = `{
\temail admin@example.com
}

example.com, www.example.com {
\t@api path /api/*   # le API
\treverse_proxy @api 127.0.0.1:8000 {
\t\theader_up Host {host}
\t}
\trespond /ok "ciao {name}" 200

\thandle_errors {
\t\trespond <<HTML
  <h1>{err.status_code}</h1>
\t\tHTML 500
\t}
}
`;
assert.equal(formatCaddy(messy), want);
assert.equal(formatCaddy(want), want);
assert.deepEqual(checkCaddy(want), []);
assert.deepEqual(checkCaddy(messy), []);

// A block never closed, a brace too many; placeholders and comments do not count.
const open = checkCaddy("example.com {\n\trespond {path}\n");
assert.equal(open.length, 1);
assert.match(open[0].message, /mai chiuso/);
assert.match(checkCaddy("a {\n}\n}\n")[0].message, /senza un blocco/);
assert.deepEqual(checkCaddy("# commento {\nexample.com {\n\theader X {http.request.host}\n}\n"), []);

console.log("caddy ok");
