import { slug } from "./Markdown";
import { tourFor } from "./tour";

/** The user manual lives in docs/manuale (readable on GitLab too) and is bundled here. */
const files = import.meta.glob("../../../docs/manuale/*.md", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
/** Technical docs (docs/tecnico), shown after the manual under «Come è fatto Skipper». */
const techFiles = import.meta.glob("../../../docs/tecnico/*.md", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const TECH_ORDER = ["architettura", "convenzioni", "note", "sicurezza", "sviluppo", "manuale", "rilascio-macos"];
/** Chapter ids of the technical docs: prefixed, «sicurezza» exists in the manual too. */
export const TECH_PREFIX = "tecnico-";

const changelog = Object.values(import.meta.glob("../../../CHANGELOG.md", { query: "?raw", import: "default", eager: true }) as Record<string, string>)[0] ?? "";

const MONTHS = ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"];
/** "[1.0.0] - 2026-11-06" → "1.0.0 — 6 novembre 2026". */
const versionTitle = (v: string, date?: string) => {
  const m = date && /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  return m ? `${v} — ${Number(m[3])} ${MONTHS[Number(m[2]) - 1]} ${m[1]}` : v;
};

/**
 * CHANGELOG.md adapted for the guide: friendly version titles, no link references,
 * no empty «Non rilasciato» section.
 */
function changelogChapter(src: string): string {
  const lines = src.replace(/\r\n/g, "\n").split("\n").filter((l) => !/^\[[^\]]+\]:\s/.test(l));
  const out: string[] = [];
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    if (/^#\s/.test(l)) {
      out.push("# Novità");
      continue;
    }
    const v = /^##\s+\[([^\]]+)\](?:\s+-\s+(\S+))?/.exec(l);
    if (v && /^non rilasciat/i.test(v[1])) {
      // Keep it only if something is listed before the next version.
      let j = i + 1;
      while (j < lines.length && !/^##\s/.test(lines[j])) j++;
      if (lines.slice(i + 1, j).some((x) => x.trim())) out.push("## In arrivo", ...lines.slice(i + 1, j));
      i = j - 1;
      continue;
    }
    out.push(v ? `## ${versionTitle(v[1], v[2])}` : l);
    if (v && tourFor(v[1])) out.push("", `[▶ Rivedi il tutorial della ${v[1]}](tutorial:${v[1]})`);
  }
  return out.join("\n");
}

/** Anchor of a version's section in the «Novità» chapter. */
export function versionTopic(version: string): string {
  const m = new RegExp(`^##\\s+\\[${version.replace(/\./g, "\\.")}\\](?:\\s+-\\s+(\\S+))?`, "m").exec(changelog);
  return `novita#${slug(versionTitle(version, m?.[1]))}`;
}

export interface Section {
  id: string;
  title: string;
  /** Plain text of the section, for search. */
  text: string;
}
export interface Chapter {
  id: string;
  /** «manuale» (user manual and Novità) or «tecnico» (docs/tecnico). */
  group: "manuale" | "tecnico";
  file: string;
  title: string;
  source: string;
  sections: Section[];
}

const strip = (s: string) =>
  s
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/<\/?kbd>/g, "")
    .replace(/[`*>#|]/g, " ")
    .replace(/\[!(NOTE|TIP|WARNING)\]/g, "")
    .replace(/\s+/g, " ")
    .trim();

const techName = (path: string) => path.split("/").pop()!.replace(/\.md$/, "");
const techRank = (path: string) => {
  const i = TECH_ORDER.indexOf(techName(path));
  return i < 0 ? TECH_ORDER.length : i;
};

const toChapter =
  (group: Chapter["group"]) =>
  ([path, source]: [string, string]): Chapter => {
    const file = path.split("/").pop()!;
    const id = group === "tecnico" ? TECH_PREFIX + techName(path) : file.replace(/^\d+-/, "").replace(/\.md$/, "");
    const title = /^#\s+(.*)$/m.exec(source)?.[1].trim() ?? id;
    const sections: Section[] = [];
    let cur: Section = { id: "", title, text: "" };
    let inCode = false;
    for (const line of source.split("\n")) {
      if (line.startsWith("```")) inCode = !inCode;
      const h = !inCode && /^##\s+(.*)$/.exec(line);
      if (h) {
        sections.push(cur);
        cur = { id: slug(h[1]), title: h[1].replace(/`/g, "").trim(), text: "" };
      } else if (!/^#\s/.test(line)) cur.text += line + "\n";
    }
    sections.push(cur);
    return { id, group, file, title, source, sections: sections.map((s) => ({ ...s, text: strip(s.text) })) };
  };

export const chapters: Chapter[] = [
  ...[...Object.entries(files), ...(changelog ? [["/99-novita.md", changelogChapter(changelog)] as [string, string]] : [])]
    .sort(([a], [b]) => a.split("/").pop()!.localeCompare(b.split("/").pop()!))
    .map(toChapter("manuale")),
  ...Object.entries(techFiles)
    .sort(([a], [b]) => techRank(a) - techRank(b) || a.localeCompare(b))
    .map(toChapter("tecnico")),
];

export { imageUrl } from "./manualImages";

/**
 * "capitolo#sezione" or "03-capitolo.md#sezione" → [chapterId, sectionId].
 * From a technical page (`from` = its chapter id) a bare "sviluppo.md" is another technical page,
 * "../manuale/03-dati.md" a chapter of the manual.
 */
export function resolveTopic(topic: string, from?: string): [string, string] {
  const [c, s = ""] = topic.split("#");
  // CHANGELOG.md (linked from the manual on GitLab) is the «Novità» chapter here.
  if (/(^|\/)CHANGELOG\.md$/i.test(c)) return ["novita", s];
  const name = c.replace(/^.*\//, "").replace(/\.md$/, "");
  if (/(^|\/)tecnico\//.test(c) || (from?.startsWith(TECH_PREFIX) && c.endsWith(".md") && !c.includes("/"))) return [TECH_PREFIX + name, s];
  return [name.replace(/^\d+-/, ""), s];
}

export interface Hit {
  chapter: Chapter;
  section: Section;
  snippet: string;
}

/** Sections containing every word of `q` (case- and accent-insensitive). */
export function searchManual(q: string): Hit[] {
  const norm = (s: string) => s.toLowerCase().normalize("NFD").replace(/[̀-ͯ]/g, "");
  const words = norm(q).split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const out: Hit[] = [];
  for (const ch of chapters) {
    for (const s of ch.sections) {
      const hay = norm(`${s.title} ${s.text}`);
      if (!words.every((w) => hay.includes(w))) continue;
      const i = Math.max(0, norm(s.text).indexOf(words[0]));
      const start = Math.max(0, i - 60);
      out.push({ chapter: ch, section: s, snippet: (start ? "…" : "") + s.text.slice(start, start + 180) + (start + 180 < s.text.length ? "…" : "") });
    }
  }
  // The manual before the technical pages, then title matches first.
  const rank = (h: Hit) => (h.chapter.group === "tecnico" ? 2 : 0) + (words.every((w) => norm(h.section.title).includes(w)) ? 0 : 1);
  return out.sort((a, b) => rank(a) - rank(b));
}
