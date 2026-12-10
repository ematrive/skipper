/** «Formatta» in the editors: Prettier (standalone), sql-formatter and xml-formatter, loaded only on first use. */
import type { Plugin } from "prettier";
import type { FormatParser } from "./fileTypes";

export interface FormatError {
  message: string;
  /** 1-based, when Prettier knows it. */
  line?: number;
  column?: number;
}

async function pluginsFor(parser: FormatParser): Promise<Plugin[]> {
  const estree = async () => (await import("prettier/plugins/estree")) as unknown as Plugin;
  switch (parser) {
    case "babel":
    case "json":
      return [(await import("prettier/plugins/babel")) as unknown as Plugin, await estree()];
    case "typescript":
      return [(await import("prettier/plugins/typescript")) as unknown as Plugin, await estree()];
    case "css":
    case "scss":
    case "less":
      return [(await import("prettier/plugins/postcss")) as unknown as Plugin];
    case "html":
    case "vue":
      // Inline <script> and <style> are formatted too.
      return [
        (await import("prettier/plugins/html")) as unknown as Plugin,
        (await import("prettier/plugins/babel")) as unknown as Plugin,
        (await import("prettier/plugins/postcss")) as unknown as Plugin,
        await estree(),
      ];
    case "yaml":
      return [(await import("prettier/plugins/yaml")) as unknown as Plugin];
    case "markdown":
      return [(await import("prettier/plugins/markdown")) as unknown as Plugin];
    case "php":
      return [(await import("@prettier/plugin-php/standalone")).default as unknown as Plugin];
    case "sql":
    case "xml":
    case "caddy":
      return [];
  }
}

/** SQL (MySQL dialect: the most common in SinLog; keywords in uppercase) and XML: not Prettier. */
async function formatOther(text: string, parser: "sql" | "xml", indent: { tabs: boolean; width: number }): Promise<string> {
  try {
    if (parser === "sql") {
      const { format } = await import("sql-formatter");
      return format(text, { language: "mysql", keywordCase: "upper", useTabs: indent.tabs, tabWidth: indent.width }) + (text.endsWith("\n") ? "\n" : "");
    }
    const xml = (await import("xml-formatter")).default;
    return xml(text, { indentation: indent.tabs ? "\t" : " ".repeat(indent.width), collapseContent: true, lineSeparator: "\n", whiteSpaceAtEndOfSelfclosingTag: true }) + (text.endsWith("\n") ? "\n" : "");
  } catch (e) {
    const message = (e instanceof Error ? e.message : String(e)).split("\n")[0];
    const m = /line (\d+)/i.exec(message);
    throw { message, line: m ? Number(m[1]) : undefined } satisfies FormatError;
  }
}

/**
 * Formats `text`, keeping the file's indentation style (tabs or N spaces) and, for PHP,
 * the PSR-12 conventions used by Laravel. Throws a FormatError.
 */
export async function formatText(text: string, parser: FormatParser, indent: { tabs: boolean; width: number }): Promise<string> {
  if (parser === "sql" || parser === "xml") return formatOther(text, parser, indent);
  // Like `caddy fmt`: always tabs.
  if (parser === "caddy") return (await import("./caddy")).formatCaddy(text);
  const prettier = await import("prettier/standalone");
  try {
    return await prettier.format(text, {
      parser,
      plugins: await pluginsFor(parser),
      useTabs: indent.tabs,
      tabWidth: indent.width,
      printWidth: parser === "php" ? 120 : 100,
      ...(parser === "php" ? { phpVersion: "8.4", braceStyle: "per-cs", trailingCommaPHP: true, singleQuote: true } : {}),
    } as Parameters<typeof prettier.format>[1]);
  } catch (e) {
    const err = e as { message?: string; loc?: { start?: { line?: number; column?: number } } };
    const message = (err.message ?? String(e)).split("\n")[0];
    throw { message, line: err.loc?.start?.line, column: err.loc?.start?.column } satisfies FormatError;
  }
}

/** Indentation used by a text: tabs, or the most common step of leading spaces (2 or 4…). */
export function detectIndent(text: string): { tabs: boolean; width: number } {
  let tabs = 0;
  const steps = new Map<number, number>();
  let prev = 0;
  for (const line of text.split("\n").slice(0, 2000)) {
    if (!line.trim()) continue;
    if (line.startsWith("\t")) {
      tabs++;
      continue;
    }
    const n = line.length - line.trimStart().length;
    const d = Math.abs(n - prev);
    if (d >= 2 && d <= 8) steps.set(d, (steps.get(d) ?? 0) + 1);
    prev = n;
  }
  const spaces = [...steps.values()].reduce((a, b) => a + b, 0);
  if (tabs > spaces) return { tabs: true, width: 4 };
  const width = [...steps.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] ?? 4;
  return { tabs: false, width };
}
