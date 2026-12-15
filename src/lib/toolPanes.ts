/**
 * Tools that can be shown side by side («Affianca»): one instance each, so never on both sides.
 * Their pane id is `tool:<name>`.
 */
import { BookmarkCheck, LifeBuoy, Diff, FolderGit2, GitCompare, HelpCircle, Home, KeyRound, LayoutDashboard, Layers, ListChecks, MessageSquareText, Newspaper, NotebookPen, Plug, ScrollText, SquareTerminal, type LucideIcon } from "lucide-react";

export const TOOL_PREFIX = "tool:";

export type SplitTool = "dashboard" | "multi" | "multicmd" | "procedures" | "diff" | "datadiff" | "profiles" | "prodlog" | "help" | "passwords" | "notes" | "prompts" | "assistance" | "news" | "mcp" | "home" | "projects";

export const SPLIT_TOOLS: { id: SplitTool; label: string; icon: LucideIcon; words: string }[] = [
  { id: "home", label: "Home", icon: Home, words: "home inizio in corso recenti oggi" },
  { id: "projects", label: "Multitasking", icon: FolderGit2, words: "multitasking progetti claude code sessioni tmux" },
  { id: "procedures", label: "Procedure", icon: ListChecks, words: "procedura runbook passi" },
  { id: "dashboard", label: "Dashboard", icon: LayoutDashboard, words: "monitor stato clienti" },
  { id: "multi", label: "Query multi-server", icon: Layers, words: "query più clienti" },
  { id: "multicmd", label: "Comandi su più server", icon: SquareTerminal, words: "comandi shell più server" },
  { id: "prodlog", label: "Registro produzione", icon: ScrollText, words: "registro log produzione" },
  { id: "diff", label: "Confronto schemi", icon: GitCompare, words: "confronto schemi diff" },
  { id: "datadiff", label: "Confronto dati", icon: Diff, words: "confronto dati diff righe" },
  { id: "profiles", label: "Profili di copia", icon: BookmarkCheck, words: "profili copia" },
  { id: "passwords", label: "Password", icon: KeyRound, words: "password segreti" },
  { id: "notes", label: "Note", icon: NotebookPen, words: "note appunti cose da fare riunioni promemoria" },
  { id: "prompts", label: "Prompt", icon: MessageSquareText, words: "prompt claude code agenti ai istruzioni" },
  { id: "assistance", label: "Assistenza", icon: LifeBuoy, words: "assistenza helpdesk indagini richieste clienti segnalazioni" },
  { id: "news", label: "Notizie", icon: Newspaper, words: "notizie news feed rss giornali specchietto" },
  { id: "mcp", label: "Servizi MCP", icon: Plug, words: "mcp strumenti servizi task ore" },
  { id: "help", label: "Guida", icon: HelpCircle, words: "guida manuale aiuto" },
];

/** The tools offered: «Multitasking» only when it is switched on (Impostazioni). */
export const splitTools = (projectsView: boolean) => SPLIT_TOOLS.filter((t) => t.id !== "projects" || projectsView);

export const toolPane = (t: SplitTool) => `${TOOL_PREFIX}${t}`;

export function toolOfPane(id: string | null | undefined): SplitTool | null {
  if (!id?.startsWith(TOOL_PREFIX)) return null;
  const t = id.slice(TOOL_PREFIX.length);
  return SPLIT_TOOLS.some((x) => x.id === t) ? (t as SplitTool) : null;
}

export const isSplitTool = (t: string): t is SplitTool => SPLIT_TOOLS.some((x) => x.id === t);

export const toolInfo = (t: SplitTool) => SPLIT_TOOLS.find((x) => x.id === t)!;
