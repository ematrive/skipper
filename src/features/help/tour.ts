/**
 * «What's new» tutorials, one per release: docs/novita/<version>.md (readable on GitLab too), and
 * step-by-step guides by topic: docs/guide/<id>.md. `# Title`, then one `## ` per slide. Images
 * and links point into ../manuale/.
 */
const files = import.meta.glob("../../../docs/novita/*.md", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const guideFiles = import.meta.glob("../../../docs/guide/*.md", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

export interface Slide {
  title: string;
  body: string;
}
export interface Tour {
  /** The release, or the guide's id. */
  version: string;
  /** A step-by-step guide (by topic) rather than the novelties of a release. */
  guide?: boolean;
  title: string;
  slides: Slide[];
}

const cmpVersion = (a: string, b: string) => {
  const pa = a.split(".").map(Number);
  const pb = b.split(".").map(Number);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) if ((pa[i] ?? 0) !== (pb[i] ?? 0)) return (pa[i] ?? 0) - (pb[i] ?? 0);
  return 0;
};

function parse(version: string, src: string): Tour {
  const lines = src.replace(/\r\n/g, "\n").split("\n");
  let title = `Novità della ${version}`;
  const slides: Slide[] = [];
  let cur: Slide | null = null;
  for (const l of lines) {
    const h1 = /^#\s+(.*)$/.exec(l);
    const h2 = /^##\s+(.*)$/.exec(l);
    if (h1) title = h1[1].trim();
    else if (h2) slides.push((cur = { title: h2[1].trim(), body: "" }));
    else if (cur) cur.body += l + "\n";
  }
  return { version, title, slides: slides.map((s) => ({ ...s, body: s.body.trim() })) };
}

/** Newest first. */
export const tours: Tour[] = Object.entries(files)
  .map(([p, src]) => parse(p.split("/").pop()!.replace(/\.md$/, ""), src))
  .filter((t) => t.slides.length)
  .sort((a, b) => cmpVersion(b.version, a.version));

export const tourFor = (version: string) => tours.find((t) => t.version === version);

/** Step-by-step guides, by title. */
export const guides: Tour[] = Object.entries(guideFiles)
  .map(([p, src]) => ({ ...parse(p.split("/").pop()!.replace(/\.md$/, ""), src), guide: true }))
  .filter((t) => t.slides.length)
  .sort((a, b) => a.title.localeCompare(b.title, "it"));

export const guideFor = (id: string) => guides.find((t) => t.version === id);
