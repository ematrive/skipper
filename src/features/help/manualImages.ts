/** Images of the manual (URLs only): kept apart from manual.ts so the tour does not pull the whole manual into the startup bundle. */
const images = import.meta.glob("../../../docs/manuale/img/*.{png,jpg,jpeg,webp,svg}", { query: "?url", import: "default", eager: true }) as Record<string, string>;

export function imageUrl(src: string): string | undefined {
  const name = src.replace(/^\.?\/?/, "");
  const hit = Object.entries(images).find(([p]) => p.endsWith("/docs/manuale/" + name));
  return hit?.[1];
}
