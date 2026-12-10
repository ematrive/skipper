/**
 * State of the git repository of a folder (File, Terminale): read when the folder changes, at the
 * window's focus, after every action and every 10 s while the panel is open. Never two reads at
 * once; a read that timed out stops the polling until «Aggiorna». Untracked files one by one only
 * with the panel open, and in the polling only while that read stays quick (large repositories).
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { toAppError } from "../../lib/api";
import { useSettings } from "../../lib/settings";
import { gitApi, type GitRepoRef, type GitStatus } from "./gitApi";

export const trustKey = (connId: string, top: string) => `${connId}|${top}`;

export interface GitRepo {
  /** Connection the repository is read on ("local" = this Mac). */
  connId: string | null;
  status: GitStatus | null;
  error: string | null;
  loading: boolean;
  /** Set for a repository being read (kind "repo"). */
  repo: GitRepoRef | null;
  /** Read now (untracked files one by one when the panel is open). */
  reload: () => void;
}

export function useGitRepo(connId: string | null, dir: string | null, open: boolean): GitRepo {
  const settings = useSettings();
  const [status, setStatus] = useState<GitStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const busy = useRef(false);
  const again = useRef<boolean | null>(null);
  /** Top of a repository of another user found for this folder (it may differ from `dir` through symlinks). */
  const foreignTop = useRef<{ key: string; top: string } | null>(null);
  /** How long the last read with every untracked file took. */
  const allMs = useRef(0);
  const paused = useRef(false);
  const args = useRef({ connId, dir, open, trusted: undefined as string | undefined });

  const isTrusted = (top: string) => !!connId && !!settings.gitTrusted[trustKey(connId, top)];
  const here = `${connId}|${dir}`;
  // Allowed by the user: the top reported by git for this folder, or a top containing `dir`.
  const trusted =
    connId && dir
      ? foreignTop.current?.key === here && isTrusted(foreignTop.current.top)
        ? foreignTop.current.top
        : Object.keys(settings.gitTrusted)
            .filter((k) => settings.gitTrusted[k] && k.startsWith(`${connId}|`))
            .map((k) => k.slice(connId.length + 1))
            .find((t) => dir === t || dir.startsWith(t.endsWith("/") ? t : `${t}/`))
      : undefined;
  args.current = { connId, dir, open, trusted };
  const trustedRef = useRef(settings.gitTrusted);
  trustedRef.current = settings.gitTrusted;

  /** `full`: untracked files one by one (panel open: opening, «Aggiorna», after an action). */
  const read = useCallback(async (full: boolean) => {
    if (busy.current) {
      again.current = (again.current ?? false) || full;
      return;
    }
    busy.current = true;
    let wantFull = full;
    try {
      for (;;) {
        again.current = null;
        const a = args.current;
        if (!a.connId || !a.dir) {
          setStatus(null);
          break;
        }
        const all = a.open && (wantFull || allMs.current < 1500);
        setLoading(true);
        try {
          const t0 = performance.now();
          let s = await gitApi.status(a.connId, a.dir, a.trusted, all);
          if (all) allMs.current = performance.now() - t0;
          // Another user's repository already allowed under its real path (symlinks): read it with the trust.
          if (s.kind === "foreign" && s.top && trustedRef.current[trustKey(a.connId, s.top)] && a.trusted !== s.top) {
            foreignTop.current = { key: `${a.connId}|${a.dir}`, top: s.top };
            s = await gitApi.status(a.connId, a.dir, s.top, all);
          } else if (s.kind === "foreign") foreignTop.current = { key: `${a.connId}|${a.dir}`, top: s.top };
          if (args.current.dir !== a.dir || args.current.connId !== a.connId) {
            again.current = again.current ?? false;
          } else {
            setStatus(s);
            setError(null);
            paused.current = false;
          }
        } catch (e) {
          const msg = toAppError(e).message;
          setError(msg);
          // Stuck read (huge repository, slow disk): no more polling until «Aggiorna».
          if (/nessuna risposta/.test(msg)) paused.current = true;
        } finally {
          setLoading(false);
        }
        if (again.current === null) break;
        wantFull = again.current;
      }
    } finally {
      busy.current = false;
    }
  }, []);

  useEffect(() => {
    setStatus(null);
    setError(null);
    paused.current = false;
    void read(false);
  }, [connId, dir, trusted, read]);

  useEffect(() => {
    if (open) void read(true);
  }, [open, read]);

  useEffect(() => {
    const onFocus = () => !paused.current && void read(false);
    window.addEventListener("focus", onFocus);
    const t = open ? setInterval(() => document.visibilityState === "visible" && !paused.current && void read(false), 10_000) : undefined;
    return () => {
      window.removeEventListener("focus", onFocus);
      if (t) clearInterval(t);
    };
  }, [open, read]);

  const reload = useCallback(() => {
    paused.current = false;
    void read(true);
  }, [read]);
  const repo = connId && status?.kind === "repo" ? { connId, top: status.top, trusted } : null;
  return { connId, status, error, loading, repo, reload };
}
