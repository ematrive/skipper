/** Workspace of a file connection: «File», plus «Terminale» for SFTP servers (not S3). */
import { FolderOpen, SquareTerminal } from "lucide-react";
import { useEffect, useState } from "react";
import type { ConnectionConfig } from "../../lib/api";
import { NAV_EVENT, takeNav, type NavRequest } from "../../lib/nav";
import { HelpButton } from "../help/HelpButton";
import type { TermRequest } from "../terminal/TerminalWorkspace";
import { FileBrowser, TerminalWorkspace } from "../views";

/** `secondary`: the same resource also on the other side of «Affianca» (that one takes the requests and owns the saved terminals). */
export function FileServerWorkspace({ conn, secondary = false }: { conn: ConnectionConfig; secondary?: boolean }) {
  const canTerm = conn.kind === "sftp" && !!conn.ssh;
  const [tab, setTab] = useState<"files" | "terminal">("files");
  const [termSeen, setTermSeen] = useState(false);
  const [termReq, setTermReq] = useState<TermRequest | null>(null);
  const [filesGoto, setFilesGoto] = useState<{ path: string; n: number } | null>(null);

  useEffect(() => {
    if (tab === "terminal") setTermSeen(true);
  }, [tab]);

  // «Apri terminale qui», «Mostra nei File», ⌘K.
  useEffect(() => {
    if (secondary) return;
    const take = () => {
      const r = takeNav(conn.id);
      if (r?.type === "files") {
        if (r.path) setFilesGoto({ path: r.path, n: Date.now() });
        setTab("files");
      } else if (r?.type === "terminal" && canTerm) {
        setTermReq({ n: Date.now(), cwd: r.cwd, command: r.command, typeOnly: r.typeOnly });
        setTab("terminal");
      }
    };
    take();
    const on = (e: Event) => (e as CustomEvent<NavRequest>).detail.connId === conn.id && take();
    window.addEventListener(NAV_EVENT, on);
    return () => window.removeEventListener(NAV_EVENT, on);
  }, [conn.id, canTerm, secondary]);

  if (!canTerm) return <FileBrowser fsId={conn.id} conn={conn} goto={filesGoto} openSection={conn.id} />;

  const btn = (id: "files" | "terminal", label: string, Icon: typeof FolderOpen) => (
    <button
      className={`flex items-center gap-1.5 rounded-md px-2.5 py-1 ${tab === id ? "bg-zinc-200 font-medium dark:bg-zinc-800" : "text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800/60"}`}
      onClick={() => setTab(id)}
    >
      <Icon className="size-4" /> {label}
    </button>
  );

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-1 border-b border-zinc-200 px-2 py-1 text-sm dark:border-zinc-800">
        {btn("files", "File", FolderOpen)}
        {btn("terminal", "Terminale", SquareTerminal)}
        <span className="flex-1" />
        <HelpButton topic={tab === "files" ? "file" : "terminale"} />
      </div>
      <div className="relative min-h-0 flex-1">
        <div className={`absolute inset-0 ${tab === "files" ? "" : "hidden"}`}>
          <FileBrowser fsId={conn.id} conn={conn} goto={filesGoto} openSection={conn.id} onShow={() => setTab("files")} />
        </div>
        <div className={`absolute inset-0 ${tab === "terminal" ? "" : "hidden"}`}>{(tab === "terminal" || termSeen) && <TerminalWorkspace conn={conn} request={termReq} openSection={conn.id} onShow={() => setTab("terminal")} secondary={secondary} />}</div>
      </div>
    </div>
  );
}
