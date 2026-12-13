/**
 * The «Prompt» page: the free prompts, not tied to a project of «Multitasking» (PromptsPane with
 * `project` null). Opened from the sidebar, ⌘K, or a free prompt chosen in «Note» (lib/prompts.ts).
 * With «Multitasking» on, its projects are read for moving a prompt into one and for listing the
 * prompts written in them.
 */
import { MessageSquareText } from "lucide-react";
import { useEffect, useState } from "react";
import { FREE_PROMPT_EVENT, takeFreePromptRequest } from "../../lib/prompts";
import type { Project } from "../../lib/projects";
import { useActive } from "../../lib/active";
import { useSettings } from "../../lib/settings";
import { HelpButton } from "../help/HelpButton";
import { projectsApi } from "../projects/projectsApi";
import { PromptsPane } from "./PromptsPane";

export function PromptsView() {
  const { projectsView } = useSettings();
  const active = useActive();
  const [projects, setProjects] = useState<Project[]>([]);
  // Names and the move menu only: whether a prompt is free never depends on this list.
  useEffect(() => {
    if (!projectsView) return setProjects([]);
    if (!active) return;
    let live = true;
    void projectsApi.list().then((l) => live && setProjects(l), () => {});
    return () => {
      live = false;
    };
  }, [projectsView, active]);

  // Taken in an effect: React may call a useState initializer twice (StrictMode).
  const [select, setSelect] = useState<{ id?: string; fresh?: boolean; n: number } | null>(null);
  useEffect(() => {
    const take = () => {
      const r = takeFreePromptRequest();
      if (r) setSelect({ id: r.select, fresh: r.fresh, n: Date.now() });
    };
    take();
    window.addEventListener(FREE_PROMPT_EVENT, take);
    return () => window.removeEventListener(FREE_PROMPT_EVENT, take);
  }, []);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="bar flex items-center gap-2 border-b border-zinc-200 px-4 py-2 dark:border-zinc-800">
        <h1 className="flex items-center gap-2 font-semibold">
          <MessageSquareText className="size-4 text-violet-600" /> Prompt
        </h1>
        <span className="text-xs text-zinc-500">liberi, per un Claude Code di questo Mac o da copiare{projectsView ? "; quelli dei progetti si scrivono in Multitasking" : ""}</span>
        <div className="flex-1" />
        <HelpButton topic="prompt" />
      </header>
      <div className="min-h-0 flex-1">
        <PromptsPane project={null} projects={projects} select={select} />
      </div>
    </div>
  );
}
