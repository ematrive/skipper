// Checks the user manual: internal links, images and the help topics used in the app
// ("capitolo#sezione") all point to something that exists; the version is the same in
// package.json, tauri.conf.json and Cargo.toml and CHANGELOG.md has its section.
//   pnpm docs:check
import { readFileSync, readdirSync, existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const dir = path.join(root, "docs/manuale");
const slug = (s) =>
  s.toLowerCase().normalize("NFD").replace(/[̀-ͯ]/g, "").replace(/<[^>]+>/g, "").replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

const files = readdirSync(dir).filter((f) => f.endsWith(".md")).sort();
const chapters = new Map(); // id -> {file, anchors}
for (const f of files) {
  const src = readFileSync(path.join(dir, f), "utf8");
  const anchors = new Set([...src.matchAll(/^#{1,4}\s+(.*)$/gm)].map((m) => slug(m[1].trim())));
  chapters.set(f.replace(/^\d+-/, "").replace(/\.md$/, ""), { file: f, src, anchors });
}
const errors = [];

// «Novità» chapter built in the app from CHANGELOG.md (same titles as manual.ts).
const MONTHS = ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"];
const changelog = readFileSync(path.join(root, "CHANGELOG.md"), "utf8");
const versions = [...changelog.matchAll(/^##\s+\[([^\]]+)\](?:\s+-\s+(\d{4})-(\d{2})-(\d{2}))?/gm)].filter((m) => !/^non rilasciat/i.test(m[1]));
chapters.set("novita", {
  file: "CHANGELOG.md",
  src: "",
  anchors: new Set(versions.map((m) => slug(m[2] ? `${m[1]} — ${Number(m[4])} ${MONTHS[Number(m[3]) - 1]} ${m[2]}` : m[1]))),
});

// Same version everywhere, with its changelog entry.
const pkgVersion = JSON.parse(readFileSync(path.join(root, "package.json"), "utf8")).version;
const tauriVersion = JSON.parse(readFileSync(path.join(root, "src-tauri/tauri.conf.json"), "utf8")).version;
const cargoVersion = /^version\s*=\s*"([^"]+)"/m.exec(readFileSync(path.join(root, "src-tauri/Cargo.toml"), "utf8"))?.[1];
if (pkgVersion !== tauriVersion || pkgVersion !== cargoVersion) {
  errors.push(`versioni diverse: package.json ${pkgVersion}, tauri.conf.json ${tauriVersion}, Cargo.toml ${cargoVersion}`);
}
if (!versions.some((m) => m[1] === pkgVersion)) errors.push(`CHANGELOG.md: manca la sezione ## [${pkgVersion}]`);

// Step-by-step guides (docs/guide/<id>.md), opened by «guida:<id>» links of the manual.
const guideDir = path.join(root, "docs/guide");
const guideFiles = existsSync(guideDir) ? readdirSync(guideDir).filter((f) => f.endsWith(".md")) : [];

const resolve = (topic, from) => {
  if (topic.startsWith("guida:")) return guideFiles.includes(`${topic.slice(6)}.md`) ? null : `guida «${topic.slice(6)}» inesistente in docs/guide`;
  const [c, s = ""] = topic.split("#");
  if (/(^|\/)CHANGELOG\.md$/i.test(c)) return existsSync(path.join(dir, c)) ? null : `file «${c}» inesistente`;
  const id = c ? c.replace(/^\d+-/, "").replace(/\.md$/, "") : from;
  const ch = chapters.get(id);
  if (!ch) return `capitolo «${c}» inesistente`;
  if (c.endsWith(".md") && c !== ch.file) return `file «${c}» inesistente (è ${ch.file})`;
  if (s && !ch.anchors.has(s)) return `sezione «${s}» inesistente in ${ch.file}`;
  return null;
};
for (const [id, ch] of chapters) {
  for (const m of ch.src.matchAll(/(!?)\[[^\]]*\]\(([^)\s]+)\)/g)) {
    const href = m[2];
    if (m[1]) {
      if (!existsSync(path.join(dir, href))) errors.push(`${ch.file}: immagine mancante ${href}`);
    } else if (!/^https?:/.test(href)) {
      const e = resolve(href.startsWith("#") ? id + href : href, id);
      if (e) errors.push(`${ch.file}: link ${href}: ${e}`);
    }
  }
}
// Topics used in the app.
const walk = (d) => readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]));
for (const f of walk(path.join(root, "src")).filter((f) => f.endsWith(".tsx") || f.endsWith(".ts"))) {
  const src = readFileSync(f, "utf8");
  const topics = [
    ...[...src.matchAll(/(?:topic|help)="([^"]+)"/g)].map((m) => m[1]),
    ...[...src.matchAll(/^\s+\w+: "([a-z-]+(?:#[a-z0-9-]+)?)",$/gm)].filter(() => src.includes("helpTopic")).map((m) => m[1]),
  ];
  if (src.includes("redis#${")) for (const s of ["chiavi", "memoria", "code-laravel", "pub-sub", "console", "server", "monitor"]) topics.push(`redis#${s}`);
  for (const t of topics) {
    const e = resolve(t, "");
    if (e) errors.push(`${path.relative(root, f)}: topic ${t}: ${e}`);
  }
}
// «What's new» tutorials (docs/novita/<version>.md, a known version) and step-by-step guides
// (docs/guide/<id>.md): slides, images and links into the manual.
const checkSlides = (folder, f) => {
  const src = readFileSync(path.join(root, folder, f), "utf8");
  if (!/^##\s/m.test(src)) errors.push(`${folder}/${f}: nessuna scheda (## titolo)`);
  for (const m of src.matchAll(/(!?)\[[^\]]*\]\(([^)\s]+)\)/g)) {
    const href = m[2];
    if (m[1]) {
      if (!existsSync(path.join(root, folder, href))) errors.push(`${folder}/${f}: immagine mancante ${href}`);
    } else if (!/^https?:/.test(href)) {
      if (!href.startsWith("../manuale/")) errors.push(`${folder}/${f}: link ${href}: deve puntare a ../manuale/`);
      else {
        const e = resolve(href.slice("../manuale/".length), "");
        if (e) errors.push(`${folder}/${f}: link ${href}: ${e}`);
      }
    }
  }
};
const novita = path.join(root, "docs/novita");
const tutorials = existsSync(novita) ? readdirSync(novita).filter((f) => f.endsWith(".md")) : [];
for (const f of tutorials) {
  const v = f.replace(/\.md$/, "");
  if (v !== pkgVersion && !versions.some((m) => m[1] === v)) errors.push(`docs/novita/${f}: la versione ${v} non è nel CHANGELOG`);
  checkSlides("docs/novita", f);
}
for (const f of guideFiles) checkSlides("docs/guide", f);

// Technical docs (docs/tecnico), also shown in the app under «Come è fatto Skipper»: links between
// them and into ../manuale/. Code spans and fenced code are skipped (examples of syntax).
const techDir = path.join(root, "docs/tecnico");
const techFiles = existsSync(techDir) ? readdirSync(techDir).filter((f) => f.endsWith(".md")) : [];
const techAnchors = new Map(techFiles.map((f) => [f, new Set([...readFileSync(path.join(techDir, f), "utf8").matchAll(/^#{1,4}\s+(.*)$/gm)].map((m) => slug(m[1].trim())))]));
for (const f of techFiles) {
  const src = readFileSync(path.join(techDir, f), "utf8").replace(/^```[\s\S]*?^```/gm, "").replace(/`[^`\n]*`/g, "");
  for (const m of src.matchAll(/(!?)\[[^\]]*\]\(([^)\s]+)\)/g)) {
    const href = m[2];
    if (/^https?:/.test(href)) continue;
    if (m[1]) {
      errors.push(`docs/tecnico/${f}: immagine ${href}: le pagine tecniche non hanno immagini`);
      continue;
    }
    let e = null;
    if (href.startsWith("../manuale/")) e = resolve(href.slice("../manuale/".length), "");
    else {
      const [c, s = ""] = href.split("#");
      const file = c || f;
      if (!techAnchors.has(file)) e = `file «${file}» inesistente in docs/tecnico (verso il manuale: ../manuale/…)`;
      else if (s && !techAnchors.get(file).has(s)) e = `sezione «${s}» inesistente in ${file}`;
    }
    if (e) errors.push(`docs/tecnico/${f}: link ${href}: ${e}`);
  }
}

if (errors.length) {
  console.error(errors.join("\n"));
  process.exit(1);
}
console.log(`manuale ok: ${chapters.size - 1} capitoli + novità, link e argomenti dell'app verificati · ${tutorials.length} tutorial · ${guideFiles.length} guide · ${techFiles.length} pagine tecniche · versione ${pkgVersion}`);
