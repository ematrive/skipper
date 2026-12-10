// Tests of the text helpers of «Notizie»: node --experimental-strip-types scripts/tests/news.test.ts
import assert from "node:assert/strict";
import { ago, articleContext, dayLabel, readingMinutes } from "../../src/lib/newsText.ts";

const now = new Date("2026-12-04T10:00:00+01:00");
assert.equal(ago("2026-12-04T08:59:30Z", now), "ora");
assert.equal(ago("2026-12-04T08:30:00Z", now), "30 min fa");
assert.equal(ago("2026-12-04T06:00:00Z", now), "3 h fa");
assert.match(ago("2026-12-04T00:30:00Z", now), /^oggi \d\d:\d\d$/);
assert.match(ago("2026-12-03T15:00:00Z", now), /^ieri \d\d:\d\d$/);
assert.equal(ago("2026-11-20T15:00:00Z", now), "20 nov");
assert.equal(ago("2025-11-20T15:00:00Z", now), "20 nov 2025");
assert.equal(ago("boh", now), "");

// The days of «Per rilevanza».
assert.equal(dayLabel("2026-12-04T08:00:00Z", now), "Oggi");
assert.equal(dayLabel("2026-12-03T12:00:00Z", now), "Ieri");
assert.equal(dayLabel("2026-12-02T12:00:00Z", now), "Mercoledì 2 dicembre");
assert.equal(dayLabel("2025-12-02T12:00:00Z", now), "Martedì 2 dicembre 2025");

const item = (n: number, extra: Partial<{ summary: string; also: string[] }> = {}) => ({
  url: `https://a.test/${n}`,
  title: `Notizia ${n}`,
  summary: extra.summary ?? "",
  source: "Il Post",
  published: "2026-12-04T08:00:00Z",
  also: extra.also ?? [],
});
assert.match(articleContext(item(1), { text: "Testo lungo.", problem: null }), /Testo dell'articolo:\nTesto lungo\.$/);
const fallback = articleContext(item(1, { summary: "Solo abstract" }), { text: "", problem: "la pagina ha pochissimo testo" });
assert.match(fallback, /Non è stato possibile leggere l'articolo \(la pagina ha pochissimo testo\)\.\nAbstract del feed: Solo abstract$/);

assert.equal(readingMinutes(""), 1);
assert.equal(readingMinutes("parola ".repeat(1000) + " — * - "), 5);
assert.equal(readingMinutes("uno due tre"), 1);

console.log("news: ok");
