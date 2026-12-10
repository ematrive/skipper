/** Remote files (SFTP, S3). An "fs id" is a file connection id, or `ssh:<connection id>` for the
 *  SSH server of a database connection (same SSH session as its tunnel). */
import { invoke } from "@tauri-apps/api/core";
import { startJob } from "../../lib/jobs";

export interface FsEntry {
  name: string;
  path: string;
  /** Directory, or a symlink to one. */
  dir: boolean;
  link: boolean;
  target?: string;
  size: number;
  /** Unix seconds. */
  modified: number | null;
  mode: number | null;
  owner: string | null;
  group: string | null;
}

export interface FsInfo {
  protocol: "sftp" | "s3" | "local";
  home: string;
  start: string;
  server: string;
  canChmod: boolean;
}

export interface TextFile {
  text: string;
  size: number;
  truncated: boolean;
  binary: boolean;
  /** Byte offset of `text` in the file (> 0 when the end was read). */
  offset: number;
  /** Last modification (unix seconds) when read. */
  modified: number | null;
}

export interface FileVersion {
  id: number;
  /** ISO 8601 UTC. */
  savedAt: string;
  size: number;
}

export interface PhpLint {
  ok: boolean;
  /** php is not available on the server (or not an SSH file system). */
  unavailable: boolean;
  line: number | null;
  message: string;
}

export type Conflict = "overwrite" | "skip" | "rename";

export interface DirSize {
  bytes: number;
  files: number;
  /** Space taken on disk (`du`), not the sum of the files' sizes. */
  onDisk: boolean;
}

/** Archives «Estrai» knows (files/ops.rs `archive_kind`). */
export const isArchive = (name: string) => /^.+\.(tar\.gz|tar\.bz2|tar\.xz|tgz|tbz2|txz|tar|zip|gz)$/i.test(name);

export const sshFsId = (connId: string) => `ssh:${connId}`;

export const fsApi = {
  open: (fsId: string) => invoke<FsInfo>("fs_open", { fsId }),
  close: (fsId: string) => invoke<void>("fs_close", { fsId }),
  list: (fsId: string, path: string) => invoke<FsEntry[]>("fs_list", { fsId, path }),
  mkdir: (fsId: string, path: string) => invoke<void>("fs_mkdir", { fsId, path }),
  rename: (fsId: string, from: string, to: string) => invoke<void>("fs_rename", { fsId, from, to }),
  remove: (fsId: string, paths: string[], jobId: string) => invoke<void>("fs_delete", { fsId, paths, jobId }),
  /** Copy on the same server; in their own folder the copies are «nome copia». The new paths. */
  copy: (fsId: string, paths: string[], destDir: string, conflict: "rename" | "skip", jobId: string) => invoke<string[]>("fs_copy", { fsId, paths, destDir, conflict, jobId }),
  dirSize: (fsId: string, path: string, jobId: string) => invoke<DirSize>("fs_dir_size", { fsId, path, jobId }),
  /** On the server (SSH): the archive's path. */
  compress: (fsId: string, paths: string[], format: "zip" | "tar.gz", jobId: string) => invoke<string>("fs_compress", { fsId, paths, format, jobId }),
  /** Next to the archive: what it held (one file or folder) or a folder named as the archive. */
  extract: (fsId: string, path: string, jobId: string) => invoke<string>("fs_extract", { fsId, path, jobId }),
  chmod: (fsId: string, path: string, mode: number) => invoke<void>("fs_chmod", { fsId, path, mode }),
  readText: (fsId: string, path: string, max?: number, tail = false) => invoke<TextFile>("fs_read_text", { fsId, path, max, tail }),
  /** Base64 bytes (images, max 10 MB). */
  readBytes: (fsId: string, path: string) => invoke<string>("fs_read_bytes", { fsId, path }),
  phpLint: (fsId: string, text: string) => invoke<PhpLint>("fs_php_lint", { fsId, text }),
  /** `previous`: the text the editor started from, archived in the local history. */
  writeText: (fsId: string, path: string, text: string, previous?: string) => invoke<void>("fs_write_text", { fsId, path, text, previous }),
  stat: (fsId: string, path: string) => invoke<FsEntry | null>("fs_stat", { fsId, path }),
  historyList: (fsId: string, path: string) => invoke<FileVersion[]>("fs_history_list", { fsId, path }),
  historyRead: (id: number) => invoke<string>("fs_history_read", { id }),
  historyClear: (fsId?: string, path?: string) => invoke<number>("fs_history_clear", { fsId, path }),
  upload: (fsId: string, title: string, localPaths: string[], remoteDir: string, conflict: Conflict) =>
    startJob("fs_upload_start", title, "bytes", { fsId, request: { localPaths, remoteDir, conflict } }),
  download: (fsId: string, title: string, remotePaths: string[], localDir: string, conflict: Conflict) =>
    startJob("fs_download_start", title, "bytes", { fsId, request: { remotePaths, localDir, conflict } }),
};

/** An app of «Apri con» (Questo Mac). */
export interface OpenWithApp {
  name: string;
  /** The .app bundle. */
  path: string;
  /** PNG data URL. */
  icon: string | null;
  /** The app a double click in the Finder uses. */
  default: boolean;
}

/** The Finder's actions on the Mac's files (backend: files/macos.rs). */
export const macApi = {
  openWithApps: (path: string) => invoke<OpenWithApp[]>("local_open_with_apps", { path }),
  /** With the default app, or with `app` (a .app bundle). */
  open: (paths: string[], app?: string) => invoke<void>("local_open", { paths, app }),
  reveal: (paths: string[]) => invoke<void>("local_reveal", { paths }),
  quickLook: (path: string) => invoke<void>("local_quicklook", { path }),
  /** The new paths («nome copia.ext»). */
  duplicate: (paths: string[]) => invoke<string[]>("local_duplicate", { paths }),
  /** The archive's path. */
  compress: (paths: string[]) => invoke<string>("local_compress", { paths }),
};

export function joinPath(dir: string, name: string): string {
  if (!dir) return name;
  return dir.endsWith("/") ? dir + name : `${dir}/${name}`;
}

export function parentPath(path: string): string {
  const t = path.replace(/\/+$/, "");
  const i = t.lastIndexOf("/");
  return i <= 0 ? (t.startsWith("/") ? "/" : "") : t.slice(0, i);
}

export function baseName(path: string): string {
  const t = path.replace(/[/\\]+$/, "");
  return t.slice(Math.max(t.lastIndexOf("/"), t.lastIndexOf("\\")) + 1);
}

/** 0o644 → "rw-r--r--" (with setuid/setgid/sticky shown like ls). */
export function modeString(mode: number | null): string {
  if (mode == null) return "";
  const rwx = (m: number, special: boolean, s: string) =>
    `${m & 4 ? "r" : "-"}${m & 2 ? "w" : "-"}${special ? (m & 1 ? s : s.toUpperCase()) : m & 1 ? "x" : "-"}`;
  return rwx(mode >> 6, !!(mode & 0o4000), "s") + rwx(mode >> 3, !!(mode & 0o2000), "s") + rwx(mode, !!(mode & 0o1000), "t");
}

/** "644" / "0755" / "rwxr-xr-x" → number, or null if invalid. */
export function parseMode(s: string): number | null {
  const t = s.trim();
  if (/^[0-7]{3,4}$/.test(t)) return parseInt(t, 8);
  if (/^[r-][w-][xsS-][r-][w-][xsS-][r-][w-][xtT-]$/.test(t)) {
    let m = 0;
    for (let i = 0; i < 9; i++) if (t[i] !== "-" && t[i] !== "S" && t[i] !== "T") m |= 1 << (8 - i);
    if (/[sS]/.test(t[2])) m |= 0o4000;
    if (/[sS]/.test(t[5])) m |= 0o2000;
    if (/[tT]/.test(t[8])) m |= 0o1000;
    // "s"/"t" include x; "S"/"T" do not (handled above by skipping them).
    return m;
  }
  return null;
}

/** "name (2).ext", "name (3).ext"…: the first not in `taken`. */
export function freeName(name: string, taken: Set<string>): string {
  const i = name.lastIndexOf(".");
  const [stem, ext] = i > 0 ? [name.slice(0, i), name.slice(i)] : [name, ""];
  for (let n = 2; ; n++) {
    const c = `${stem} (${n})${ext}`;
    if (!taken.has(c)) return c;
  }
}
