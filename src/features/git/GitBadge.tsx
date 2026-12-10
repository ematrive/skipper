/** Branch of the repository of the current folder, in the bar of File and Terminale: opens the Git panel. */
import { GitBranch, Loader2, ShieldAlert } from "lucide-react";
import type { GitRepo } from "./useGitRepo";

/** `fill`: in a narrow bar the badge takes the room left and shortens the branch name («…») instead of pushing the other buttons out. */
export function GitBadge({ git, open, onClick, fill }: { git: GitRepo; open: boolean; onClick: () => void; fill?: boolean }) {
  const s = git.status;
  if (!s || (s.kind !== "repo" && s.kind !== "foreign")) return null;
  const ring = open ? "ring-1 ring-sky-500" : "";
  if (s.kind === "foreign")
    return (
      <button
        className={`btn shrink-0 px-1.5 py-0.5 text-xs text-amber-700 dark:text-amber-400 ${ring}`}
        onClick={onClick}
        title={`Repository git di «${s.owner || "un altro utente"}»: non viene letto finché non lo consenti (clic per i dettagli)`}
      >
        <ShieldAlert className="size-3.5" /> Repo di {s.owner || "altro utente"}
      </button>
    );
  const changed = s.files.length;
  const conflicts = s.files.filter((f) => f.conflict).length;
  return (
    <button
      className={`btn gap-1 px-1.5 py-0.5 font-mono text-xs ${fill ? "min-w-0 shrink" : "shrink-0"} ${ring}`}
      onClick={onClick}
      title={`Repository git ${s.top}\n${s.detached ? `Detached HEAD su ${s.head}` : `Branch ${s.branch}`}${s.upstream ? ` → ${s.upstream}` : " (senza upstream)"}\n${changed} file modificati${s.operation ? `\n${s.operation} in corso` : ""}\nClic: pannello Git`}
    >
      {git.loading ? <Loader2 className="size-3.5 shrink-0 animate-spin" /> : <GitBranch className="size-3.5 shrink-0" />}
      <span className={fill ? "min-w-0 truncate" : "max-w-32 truncate"}>{s.detached ? `(${s.head ?? "detached"})` : s.branch}</span>
      {s.ahead > 0 && <span className="text-sky-600">↑{s.ahead}</span>}
      {s.behind > 0 && <span className="text-amber-600">↓{s.behind}</span>}
      {changed > 0 && <span className={conflicts ? "text-red-600" : "text-zinc-500"}>•{changed}</span>}
      {s.operation && <span className="text-red-600">{s.operation}</span>}
    </button>
  );
}
