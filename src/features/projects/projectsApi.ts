/** «Multitasking»: the personal list of projects and the state of the development server (backend: src-tauri/src/projects.rs). */
import { invoke } from "@tauri-apps/api/core";
import type { Project, DevStatus } from "../../lib/projects";

export const projectsApi = {
  list: () => invoke<Project[]>("projects_list"),
  /** New (empty id) or changed; returns it as saved. */
  save: (project: Project) => invoke<Project>("projects_save", { project }),
  delete: (id: string) => invoke<void>("projects_delete", { id }),
  /** tmux panes, Claude Code processes and the state of `paths` (folders, also «~/…») on the server. */
  status: (serverId: string, paths: string[]) => invoke<DevStatus>("projects_status", { serverId, paths }),
  /** Ends a Claude Code that is in no tmux session: a background session with `claude stop`, any other with SIGTERM. */
  claudeStop: (serverId: string, pid: number) => invoke<void>("projects_claude_stop", { serverId, pid }),
  /** Git repositories under ~/projects of the server («~/…»), for the folder of a project. */
  repos: (serverId: string) => invoke<string[]>("projects_repos", { serverId }),
};
