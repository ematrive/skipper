/** «Multitasking»: the personal list of projects and the state of the development server (backend: src-tauri/src/projects.rs). */
import { invoke } from "@tauri-apps/api/core";
import type { Project, DevStatus } from "../../lib/projects";
import type { Brief } from "../../lib/promptAi";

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
  /** Files of the project's repository (relative paths), for `@` in «Prompt». */
  files: (serverId: string, path: string) => invoke<string[]>("projects_files", { serverId, path }),
  /** Branch, changes, last commits and CLAUDE.md of the project, as context of its prompts. */
  brief: (serverId: string, path: string) => invoke<Brief>("projects_brief", { serverId, path }),
  /** Functions, classes and types defined in the project, for `@` in «Prompt». */
  symbols: (serverId: string, path: string) => invoke<{ name: string; kind: string; file: string; line: number }[]>("projects_symbols", { serverId, path }),
  /** Adds `rules` as points to the project's CLAUDE.md (only appends). */
  appendClaudeMd: (serverId: string, path: string, rules: string[]) => invoke<void>("projects_append_claude_md", { serverId, path, rules }),
  /** What runs in front in the terminal of Questo Mac whose shell is `pid` (null: nothing). */
  localForeground: (pid: number) => invoke<string | null>("local_foreground", { pid }),
  /** What runs in front in tmux session `session` now (null: no such session). */
  activePane: (serverId: string, session: string) => invoke<{ command: string; inMode: boolean; shellMode: boolean } | null>("projects_active_pane", { serverId, session }),
};
