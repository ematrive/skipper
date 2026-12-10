/**
 * File types of the remote editor: recognised from the name (extension or well-known names)
 * or from the shebang, each with its CodeMirror language (loaded on demand), Prettier parser,
 * checks and preview mode.
 */
import type { Extension } from "@codemirror/state";

export type FormatParser = "babel" | "json" | "typescript" | "css" | "scss" | "less" | "html" | "vue" | "yaml" | "markdown" | "php" | "sql" | "xml" | "caddy";
export type LintKind = "json" | "jsonl" | "yaml" | "env" | "php" | "csv" | "caddy";

export interface FileType {
  id: string;
  label: string;
  load: () => Promise<Extension>;
  format?: FormatParser;
  lint?: LintKind;
  /** Markdown: side-by-side preview. */
  markdown?: boolean;
  /** Opened from the end (logs). */
  tail?: boolean;
  /** CSV: table view next to the text. */
  table?: boolean;
}

/**
 * Old-style modes (.env, nginx, shell, logs…): the editor theme does not colour all of their
 * tokens, so they get an explicit style that works in light and dark.
 */
const legacy = async (mode: () => Promise<Parameters<typeof import("@codemirror/language").StreamLanguage.define>[0]>) => {
  const { StreamLanguage, HighlightStyle, syntaxHighlighting } = await import("@codemirror/language");
  const { Prec } = await import("@codemirror/state");
  const { tags: t } = await import("@lezer/highlight");
  const style = HighlightStyle.define([
    { tag: [t.comment, t.lineComment, t.meta], color: "#8b8b93" },
    { tag: t.invalid, color: "#ef4444", fontWeight: "bold" },
    { tag: [t.keyword, t.definitionKeyword], color: "#d97706" },
    { tag: [t.atom, t.bool], color: "#0ea5e9" },
    { tag: [t.string, t.special(t.string)], color: "#16a34a" },
    { tag: t.number, color: "#a855f7" },
    { tag: [t.propertyName, t.definition(t.variableName), t.variableName], color: "#0284c7" },
    { tag: [t.operator, t.punctuation], color: "#8b8b93" },
  ]);
  return [StreamLanguage.define(await mode()), Prec.highest(syntaxHighlighting(style))];
};

const plain: FileType = { id: "text", label: "Testo", load: async () => [] };

export const FILE_TYPES: FileType[] = [
  plain,
  { id: "php", label: "PHP", load: async () => (await import("@codemirror/lang-php")).php(), format: "php", lint: "php" },
  { id: "html", label: "HTML", load: async () => (await import("@codemirror/lang-html")).html(), format: "html" },
  { id: "vue", label: "Vue", load: async () => (await import("@codemirror/lang-html")).html(), format: "vue" },
  { id: "css", label: "CSS", load: async () => (await import("@codemirror/lang-css")).css(), format: "css" },
  { id: "scss", label: "SCSS", load: async () => (await import("@codemirror/lang-css")).css(), format: "scss" },
  { id: "less", label: "LESS", load: async () => (await import("@codemirror/lang-css")).css(), format: "less" },
  { id: "js", label: "JavaScript", load: async () => (await import("@codemirror/lang-javascript")).javascript({ jsx: true }), format: "babel" },
  { id: "ts", label: "TypeScript", load: async () => (await import("@codemirror/lang-javascript")).javascript({ typescript: true, jsx: true }), format: "typescript" },
  { id: "json", label: "JSON", load: async () => (await import("@codemirror/lang-json")).json(), format: "json", lint: "json" },
  { id: "jsonl", label: "JSON Lines", load: async () => (await import("@codemirror/lang-json")).json(), lint: "jsonl" },
  { id: "csv", label: "CSV / TSV", load: async () => (await import("./csvMode")).csvColumns(), lint: "csv", table: true },
  { id: "yaml", label: "YAML", load: async () => (await import("@codemirror/lang-yaml")).yaml(), format: "yaml", lint: "yaml" },
  { id: "xml", label: "XML / SVG", load: async () => (await import("@codemirror/lang-xml")).xml(), format: "xml" },
  { id: "markdown", label: "Markdown", load: async () => (await import("@codemirror/lang-markdown")).markdown(), format: "markdown", markdown: true },
  { id: "python", label: "Python", load: async () => (await import("@codemirror/lang-python")).python() },
  { id: "sql", label: "SQL", load: async () => (await import("@codemirror/lang-sql")).sql(), format: "sql" },
  { id: "env", label: ".env", load: () => legacy(async () => (await import("@codemirror/legacy-modes/mode/properties")).properties), lint: "env" },
  { id: "ini", label: "INI / properties", load: () => legacy(async () => (await import("@codemirror/legacy-modes/mode/properties")).properties) },
  { id: "toml", label: "TOML", load: () => legacy(async () => (await import("@codemirror/legacy-modes/mode/toml")).toml) },
  { id: "shell", label: "Shell", load: () => legacy(async () => (await import("@codemirror/legacy-modes/mode/shell")).shell) },
  { id: "nginx", label: "nginx", load: () => legacy(async () => (await import("@codemirror/legacy-modes/mode/nginx")).nginx) },
  { id: "caddy", label: "Caddyfile", load: () => legacy(async () => (await import("./caddy")).caddyMode), format: "caddy", lint: "caddy" },
  { id: "dockerfile", label: "Dockerfile", load: () => legacy(async () => (await import("@codemirror/legacy-modes/mode/dockerfile")).dockerFile) },
  { id: "http", label: "Richieste HTTP", load: () => legacy(async () => (await import("@codemirror/legacy-modes/mode/http")).http) },
  { id: "jinja", label: "Twig / Jinja", load: () => legacy(async () => (await import("@codemirror/legacy-modes/mode/jinja2")).jinja2) },
  { id: "diff", label: "Diff / patch", load: () => legacy(async () => (await import("@codemirror/legacy-modes/mode/diff")).diff) },
  { id: "log", label: "Log", load: () => legacy(async () => (await import("./logMode")).logMode), tail: true },
];

const byId = new Map(FILE_TYPES.map((t) => [t.id, t]));
export const fileType = (id: string): FileType => byId.get(id) ?? plain;

const EXT: Record<string, string> = {
  php: "php", phtml: "php", inc: "php",
  html: "html", htm: "html", vue: "vue", svelte: "html",
  css: "css", scss: "scss", sass: "scss", less: "less",
  js: "js", mjs: "js", cjs: "js", jsx: "js",
  ts: "ts", tsx: "ts", mts: "ts", cts: "ts",
  json: "json", jsonc: "json", lock: "json", map: "json", webmanifest: "json",
  jsonl: "jsonl", ndjson: "jsonl",
  csv: "csv", tsv: "csv", tab: "csv",
  yml: "yaml", yaml: "yaml", neon: "yaml",
  xml: "xml", svg: "xml", xsd: "xml", xsl: "xml", plist: "xml", wsdl: "xml",
  md: "markdown", markdown: "markdown",
  py: "python",
  sql: "sql",
  ini: "ini", cfg: "ini", properties: "ini", cnf: "ini",
  service: "ini", timer: "ini", socket: "ini", mount: "ini", path: "ini", target: "ini", network: "ini", netdev: "ini", link: "ini",
  toml: "toml",
  sh: "shell", bash: "shell", zsh: "shell",
  conf: "nginx",
  dockerfile: "dockerfile",
  caddyfile: "caddy", caddy: "caddy",
  diff: "diff", patch: "diff",
  http: "http", rest: "http",
  twig: "jinja", j2: "jinja", jinja: "jinja", jinja2: "jinja",
  log: "log", out: "log",
};

const NAMES: Record<string, string> = {
  ".env": "env", artisan: "php", dockerfile: "dockerfile", containerfile: "dockerfile", makefile: "shell",
  ".htaccess": "ini", ".gitignore": "ini", ".dockerignore": "ini", ".editorconfig": "ini", crontab: "shell",
  ".bashrc": "shell", ".profile": "shell", ".bash_profile": "shell", ".zshrc": "shell",
  "composer.lock": "json", "package-lock.json": "json", "yarn.lock": "yaml",
  "supervisord.conf": "ini", "mosquitto.conf": "ini", caddyfile: "caddy",
};

/** Images shown as such (not as text). */
export const IMAGE_EXT = new Set(["png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "bmp", "avif"]);

export function extOf(name: string): string {
  const n = name.toLowerCase();
  const i = n.lastIndexOf(".");
  return i > 0 ? n.slice(i + 1) : "";
}

export function isImage(name: string): boolean {
  return IMAGE_EXT.has(extOf(name));
}

/** Type from the file name and, when the name says nothing, its first line (shebang). */
export function detectType(name: string, firstLine = ""): string {
  const n = name.toLowerCase();
  if (NAMES[n]) return NAMES[n];
  if (n === ".env" || n.startsWith(".env.") || n.endsWith(".env")) return "env";
  if (n.endsWith(".blade.php")) return "php";
  if (/^dockerfile[.-]/.test(n)) return "dockerfile";
  if (/^caddyfile[.-]/.test(n)) return "caddy";
  if (/(^|\.)nginx|sites-(available|enabled)/.test(n)) return "nginx";
  if (/\.log(\.\d+)?$/.test(n) || /^laravel-\d{4}-\d{2}-\d{2}\.log$/.test(n)) return "log";
  const ext = extOf(n);
  // A .conf in sections ([program:x] of supervisor, [Unit]…) is INI, not nginx.
  if (ext === "conf" && /^\s*\[[^\]]+\]/.test(firstLine)) return "ini";
  if (EXT[ext]) return EXT[ext];
  const she = /^#!\s*(\S+)(?:\s+(\S+))?/.exec(firstLine.trim());
  if (she) {
    const exe = she[1].endsWith("/env") && she[2] ? she[2] : she[1];
    const prog = exe.slice(exe.lastIndexOf("/") + 1).replace(/[\d.]+$/, "");
    if (prog === "php") return "php";
    if (["sh", "bash", "zsh", "dash", "ash", "ksh"].includes(prog)) return "shell";
    if (prog === "python") return "python";
    if (prog === "node" || prog === "deno" || prog === "bun") return "js";
  }
  if (firstLine.startsWith("<?php")) return "php";
  if (/^\s*[{[]/.test(firstLine) && ext === "") return "text";
  return "text";
}

/** Type chosen by hand for an extension (remembered), else the detected one. */
export function preferredType(name: string, firstLine: string): string {
  const key = extOf(name) || name.toLowerCase();
  try {
    const v = localStorage.getItem(`files:type:${key}`);
    if (v && byId.has(v)) return v;
  } catch {
    /* not available */
  }
  return detectType(name, firstLine);
}

export function rememberType(name: string, id: string) {
  const key = extOf(name) || name.toLowerCase();
  try {
    if (id === detectType(name)) localStorage.removeItem(`files:type:${key}`);
    else localStorage.setItem(`files:type:${key}`, id);
  } catch {
    /* not persisted */
  }
}
