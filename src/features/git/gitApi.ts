/** Git in File and Terminale (backend: src-tauri/src/git.rs). `connId`: connection id, "local" = this Mac. */
import { invoke } from "@tauri-apps/api/core";

export interface GitFile {
  path: string;
  orig: string | null;
  /** Index letter (M A D R C T, " " none, "?" untracked, "U" conflict). */
  x: string;
  /** Working tree letter. */
  y: string;
  conflict: boolean;
  untracked: boolean;
}

export interface GitStatus {
  kind: "repo" | "none" | "foreign" | "nogit" | "nodir";
  top: string;
  branch: string | null;
  head: string | null;
  detached: boolean;
  upstream: string | null;
  ahead: number;
  behind: number;
  files: GitFile[];
  stashes: number;
  operation: string | null;
  userName: string;
  userEmail: string;
  sshUser: string;
  owner: string;
  remote: string | null;
  untrackedAll: boolean;
}

export interface GitText {
  text: string;
  binary: boolean;
  tooBig: boolean;
  missing: boolean;
}

export interface GitCommit {
  hash: string;
  short: string;
  author: string;
  email: string;
  time: number;
  parents: string[];
  refs: string;
  subject: string;
}

export interface GitChange {
  status: string;
  path: string;
  orig: string | null;
}

export interface GitRef {
  kind: "local" | "remote" | "tag";
  name: string;
  commit: string;
  upstream: string | null;
  ahead: number;
  behind: number;
  gone: boolean;
  time: number;
  current: boolean;
  subject: string;
}

export interface GitStash {
  index: number;
  time: number;
  message: string;
}

export interface BlameLine {
  hash: string;
  author: string;
  time: number;
  summary: string;
  text: string;
}

export type GitAction =
  | { type: "stage"; paths: string[] }
  | { type: "addIntent"; paths: string[] }
  | { type: "unstage"; paths: string[] }
  | { type: "discard"; paths: string[] }
  | { type: "commit"; message: string; amend: boolean; paths?: string[] }
  | { type: "fetch" }
  | { type: "pull" }
  | { type: "pullRebase" }
  | { type: "cherryPick"; hash: string; mainline: number | null }
  | { type: "revert"; hash: string; mainline: number | null }
  | { type: "opContinue"; op: string }
  | { type: "opAbort"; op: string }
  | { type: "push"; remote: string | null; branch: string | null }
  | { type: "checkout"; target: string; kind: "branch" | "remote" | "commit" }
  | { type: "createBranch"; name: string; start: string | null; checkout: boolean }
  | { type: "deleteBranch"; name: string; force: boolean }
  | { type: "merge"; name: string }
  | { type: "mergeAbort" }
  | { type: "tag"; name: string; target: string | null }
  | { type: "stashPush"; message: string | null; untracked: boolean }
  | { type: "stashApply"; index: number }
  | { type: "stashPop"; index: number }
  | { type: "stashDrop"; index: number };

export interface GitRunResult {
  ok: boolean;
  output: string;
  needsTerminal: boolean;
  noIdentity: boolean;
  command: string;
}

/** Where the repository is read: connection, top folder and the trust for a repo of another user. */
export interface GitRepoRef {
  connId: string;
  top: string;
  trusted?: string;
}

const r = (g: GitRepoRef) => ({ connId: g.connId, top: g.top, trusted: g.trusted ?? null });

export const gitApi = {
  status: (connId: string, dir: string, trusted: string | undefined, untrackedAll: boolean) => invoke<GitStatus>("git_status", { connId, dir, trusted: trusted ?? null, untrackedAll }),
  /** rev: a commit, "" the index, null the file on disk. */
  text: (g: GitRepoRef, rev: string | null, path: string) => invoke<GitText>("git_text", { ...r(g), rev, path }),
  log: (g: GitRepoRef, all: boolean, path?: string, limit = 200, refs: string[] = [], authors: string[] = []) => invoke<GitCommit[]>("git_log", { ...r(g), all, limit, path: path ?? null, refs, authors }),
  /** What the Assistente reads: the next commit (stage + `paths`) or one commit. */
  aiContext: (g: GitRepoRef, source: { kind: "commit"; paths: string[]; amend: boolean } | { kind: "show"; rev: string }) => invoke<{ text: string; truncated: boolean }>("git_ai_context", { ...r(g), source }),
  commitBody: (g: GitRepoRef, hash: string) => invoke<string>("git_commit_body", { ...r(g), hash }),
  commitFiles: (g: GitRepoRef, hash: string, parent: string | null) => invoke<GitChange[]>("git_commit_files", { ...r(g), hash, parent }),
  refs: (g: GitRepoRef) => invoke<GitRef[]>("git_refs", r(g)),
  stashes: (g: GitRepoRef) => invoke<GitStash[]>("git_stashes", r(g)),
  blame: (g: GitRepoRef, path: string) => invoke<BlameLine[]>("git_blame", { ...r(g), path }),
  preview: (action: GitAction) => invoke<string>("git_preview", { action }),
  run: (g: GitRepoRef, action: GitAction) => invoke<GitRunResult>("git_run", { ...r(g), action }),
};
