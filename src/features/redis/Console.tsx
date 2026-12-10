import { Eraser } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { errMsg, redisApi, type ConnectionConfig } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { dangerousRedis, fmtReply } from "./format";

interface Entry {
  db: number;
  line: string;
  out: string;
  error: boolean;
  ms?: number;
}

const MAX_ENTRIES = 500;

export function Console({ conn, db, onSelect }: { conn: ConnectionConfig; db: number; onSelect: (db: number) => void }) {
  const [entries, setEntries] = useState<Entry[]>([]);
  const [line, setLine] = useState("");
  const [busy, setBusy] = useState(false);
  const history = useRef<string[]>([]);
  const histPos = useRef(-1);
  const bottom = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [entries]);

  const push = (e: Entry) => setEntries((es) => [...es, e].slice(-MAX_ENTRIES));

  const run = async () => {
    const cmd = line.trim();
    if (!cmd || busy) return;
    history.current = [cmd, ...history.current.filter((h) => h !== cmd)].slice(0, 200);
    histPos.current = -1;
    const danger = dangerousRedis(cmd);
    const isKeys = /^keys\s/i.test(cmd);
    if (danger && (conn.production || isKeys || /^flush/i.test(cmd))) {
      const ok = conn.production
        ? await confirmProd({ action: "Eseguire il comando", target: conn.name, detail: `${cmd}\n\n${danger}`, button: "Esegui" })
        : await confirmDialog({ title: "Conferma comando", body: `${cmd}\n\n${danger}`, confirmLabel: "Esegui", danger: true });
      if (!ok) return;
    }
    setBusy(true);
    setLine("");
    try {
      const o = await redisApi.console(conn.id, db, cmd);
      push({ db, line: cmd, out: fmtReply(o.reply), error: o.reply.t === "err", ms: o.elapsedMs });
      if (o.select != null) onSelect(o.select);
    } catch (e) {
      push({ db, line: cmd, out: `(error) ${errMsg(e)}`, error: true });
    } finally {
      setBusy(false);
      input.current?.focus();
    }
  };

  const onKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") return void run();
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      const h = history.current;
      const pos = e.key === "ArrowUp" ? Math.min(histPos.current + 1, h.length - 1) : Math.max(histPos.current - 1, -1);
      histPos.current = pos;
      setLine(pos >= 0 ? h[pos] : "");
    }
    if (e.key === "l" && e.ctrlKey) {
      e.preventDefault();
      setEntries([]);
    }
  };

  return (
    <div className="flex h-full flex-col bg-white font-mono text-xs dark:bg-zinc-950" onClick={() => window.getSelection()?.isCollapsed && input.current?.focus()}>
      <div className="min-h-0 flex-1 overflow-auto p-3 select-text">
        {entries.length === 0 && (
          <p className="text-zinc-500">
            Comandi come in redis-cli (virgolette per argomenti con spazi). ↑/↓ cronologia, Ctrl+L pulisce. SUBSCRIBE, MONITOR e i comandi bloccanti non sono
            disponibili; SELECT cambia il DB del workspace.
          </p>
        )}
        {entries.map((e, i) => (
          <div key={i} className="mb-2">
            <div className="text-sky-700 dark:text-sky-400">
              <span className="text-zinc-400">db{e.db}&gt; </span>
              {e.line}
              {e.ms != null && <span className="ml-2 text-zinc-400">({e.ms} ms)</span>}
            </div>
            <pre className={`whitespace-pre-wrap ${e.error ? "text-red-700 dark:text-red-400" : ""}`}>{e.out}</pre>
          </div>
        ))}
        <div ref={bottom} />
      </div>
      <div className="flex items-center gap-2 border-t border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="text-zinc-400">db{db}&gt;</span>
        <input
          ref={input}
          className="flex-1 bg-transparent outline-none"
          value={line}
          onChange={(e) => setLine(e.target.value)}
          onKeyDown={onKey}
          disabled={busy}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          placeholder="es. HGETALL chiave"
        />
        <button className="rounded p-1 text-zinc-400 hover:bg-zinc-200 dark:hover:bg-zinc-800" title="Pulisci" onClick={() => setEntries([])}>
          <Eraser className="size-3.5" />
        </button>
      </div>
    </div>
  );
}
