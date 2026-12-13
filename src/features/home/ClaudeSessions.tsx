/**
 * «Claude Code» in the Home: the Claude Code sessions of this Mac (any terminal or editor), seen
 * through the hooks of the `skipper` plugin (src-tauri/src/claude_sessions.rs). A click brings
 * the Skipper terminal tab it runs in to the front, or opens a terminal in its folder.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Circle, GitBranch, Sparkles } from "lucide-react";
import { useEffect, useState } from "react";
import { useActive } from "../../lib/active";
import { navigate } from "../../lib/nav";
import { useOpenItems, type OpenItem } from "../../lib/openitems";
import { terminalOfSession } from "../terminal/openTerminals";

export type ClaudeState = "ready" | "working" | "permission" | "waiting";

export interface ClaudeSession {
  id: string;
  cwd: string;
  project: string;
  branch: string | null;
  title: string | null;
  state: ClaudeState;
  since: number;
  lastEvent: number;
  message: string | null;
  pids: number[];
  tmux: string | null;
}

/** Wrappers of src-tauri/src/claude_sessions.rs. */
export const claudeSessionsApi = {
  list: () => invoke<ClaudeSession[]>("claude_sessions_list"),
};

/** The sessions, updated by the `claude-sessions` event and, while shown, every 30 s (a closed terminal sends nothing). */
export function useClaudeSessions(): ClaudeSession[] {
  const [list, setList] = useState<ClaudeSession[]>([]);
  const active = useActive();
  useEffect(() => {
    let alive = true;
    const load = () => void claudeSessionsApi.list().then((l) => alive && setList(l ?? []), () => {});
    load();
    const un = listen<ClaudeSession[]>("claude-sessions", (e) => alive && setList(e.payload ?? []));
    const timer = active ? window.setInterval(load, 30_000) : undefined;
    return () => {
      alive = false;
      window.clearInterval(timer);
      void un.then((f) => f()).catch(() => {});
    };
  }, [active]);
  return list;
}

export const CLAUDE_STATE_LABEL: Record<ClaudeState, string> = { ready: "Pronta", working: "Al lavoro", permission: "Aspetta un permesso", waiting: "Ha finito, aspetta te" };
const DOT: Record<ClaudeState, string> = {
  ready: "fill-zinc-400 text-zinc-400",
  working: "fill-emerald-500 text-emerald-500 motion-safe:animate-pulse",
  permission: "fill-amber-500 text-amber-500",
  waiting: "fill-sky-500 text-sky-500",
};
const ORDER: Record<ClaudeState, number> = { permission: 0, waiting: 1, working: 2, ready: 3 };

function since(ms: number, now: number) {
  const m = Math.floor((now - ms) / 60_000);
  return m < 1 ? "adesso" : m < 60 ? `da ${m} min` : `da ${Math.floor(m / 60)} h ${m % 60 ? `${m % 60} min` : ""}`.trim();
}

export function ClaudeSessions({ onGo }: { onGo: (it: OpenItem) => void }) {
  const sessions = useClaudeSessions();
  const { items } = useOpenItems();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(t);
  }, []);
  if (!sessions.length) return null;
  const sorted = [...sessions].sort((a, b) => ORDER[a.state] - ORDER[b.state] || b.lastEvent - a.lastEvent);
  const go = (s: ClaudeSession) => {
    const tab = terminalOfSession(s.pids, s.tmux);
    const it = tab ? items.find((i) => i.icon === "terminal" && i.tab === tab) : undefined;
    if (it) onGo(it);
    else navigate({ type: "terminal", connId: "local", cwd: s.cwd });
  };
  return (
    <section>
      <h2 className="mb-2 flex items-center gap-2 text-xs font-semibold tracking-wide text-zinc-500 uppercase">
        <Sparkles className="size-3.5" /> Claude Code
        <span className="font-normal normal-case">· {sessions.length === 1 ? "1 sessione" : `${sessions.length} sessioni`} su questo Mac</span>
      </h2>
      <div className="rounded-lg border border-zinc-200 bg-white p-1 dark:border-zinc-800 dark:bg-zinc-900">
        {sorted.map((s) => {
          const inSkipper = !!terminalOfSession(s.pids, s.tmux);
          return (
            <button
              key={s.id}
              className={`flex w-full items-center gap-2 rounded px-2 py-1 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800 ${s.state === "permission" ? "bg-amber-50 dark:bg-amber-950/30" : ""}`}
              onClick={() => go(s)}
              title={[s.cwd, s.message, inSkipper ? "Vai al terminale" : "Apri un terminale in questa cartella"].filter(Boolean).join("\n")}
            >
              <Circle className={`size-2 shrink-0 ${DOT[s.state]}`} />
              <span className="shrink-0 font-medium">{s.project}</span>
              {s.branch && (
                <span className="flex shrink-0 items-center gap-0.5 text-xs text-zinc-500">
                  <GitBranch className="size-3" />
                  {s.branch}
                </span>
              )}
              <span className="min-w-0 flex-1 truncate text-xs text-zinc-500">{s.title}</span>
              <span className={`shrink-0 text-xs ${s.state === "permission" ? "font-medium text-amber-600" : "text-zinc-500"}`}>
                {CLAUDE_STATE_LABEL[s.state]} · {since(s.since, now)}
              </span>
            </button>
          );
        })}
      </div>
    </section>
  );
}
