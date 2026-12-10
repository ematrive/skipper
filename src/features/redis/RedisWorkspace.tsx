import { Activity, Database, HardDrive, KeyRound, ListOrdered, Radio, Server, SquareTerminal } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { errMsg, redisApi, redisToolsApi, type ConnectionConfig, type RBytes } from "../../lib/api";
import { NAV_EVENT, takeNav, type NavRequest } from "../../lib/nav";
import { LaravelQueuesView } from "./LaravelQueuesView";
import { MemoryView } from "./MemoryView";
import { PubSubView } from "./PubSubView";
import { Console } from "./Console";
import { KeyBrowser } from "./KeyBrowser";
import { Monitor } from "./Monitor";
import { ServerInfo } from "./ServerInfo";
import { HelpButton } from "../help/HelpButton";

type TabId = "keys" | "console" | "server" | "monitor" | "memory" | "queues" | "pubsub";

const TABS: { id: TabId; label: string; icon: typeof KeyRound }[] = [
  { id: "keys", label: "Chiavi", icon: KeyRound },
  { id: "memory", label: "Memoria", icon: HardDrive },
  { id: "queues", label: "Code Laravel", icon: ListOrdered },
  { id: "pubsub", label: "Pub/Sub", icon: Radio },
  { id: "console", label: "Console", icon: SquareTerminal },
  { id: "server", label: "Server", icon: Server },
  { id: "monitor", label: "Monitor", icon: Activity },
];

export function RedisWorkspace({ conn }: { conn: ConnectionConfig }) {
  const [tab, setTab] = useState<TabId>("keys");
  const [db, setDb] = useState(conn.redisDb ?? 0);
  const [dbs, setDbs] = useState<{ count: number; keyspace: [number, number][] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [focusKey, setFocusKey] = useState<RBytes | null>(null);
  const [hasQueues, setHasQueues] = useState(false);
  useEffect(() => {
    setHasQueues(false);
    redisToolsApi.laravelQueues(conn.id, db).then(
      (q) => setHasQueues(q.length > 0),
      () => {},
    );
  }, [conn.id, db]);

  // «Code Laravel» from the server's Laravel section.
  useEffect(() => {
    const take = () => {
      const r = takeNav(conn.id);
      if (r?.type === "redisTab") setTab(r.tab);
    };
    take();
    const on = (e: Event) => (e as CustomEvent<NavRequest>).detail.connId === conn.id && take();
    window.addEventListener(NAV_EVENT, on);
    return () => window.removeEventListener(NAV_EVENT, on);
  }, [conn.id]);

  const loadDbs = useCallback(() => {
    redisApi.databases(conn.id).then(setDbs, (e) => setError(errMsg(e)));
  }, [conn.id]);
  useEffect(() => {
    loadDbs();
  }, [loadDbs]);

  const keysIn = (n: number) => dbs?.keyspace.find(([d]) => d === n)?.[1];

  return (
    <div className="flex h-full flex-col">
      <div className="flex shrink-0 items-center gap-1 border-b border-zinc-200 bg-zinc-100/60 px-2 py-1 dark:border-zinc-800 dark:bg-zinc-900/60">
        <label
          className="mr-2 flex items-center gap-1.5 rounded-md border border-zinc-300 bg-white py-0.5 pr-1 pl-2 font-medium dark:border-zinc-700 dark:bg-zinc-800"
          title="Database Redis: puoi cambiarlo in qualsiasi momento"
        >
          <Database className="size-3.5 text-red-500" />
          DB
          <select className="bg-white py-0.5 font-mono outline-none dark:bg-zinc-800" value={db} onChange={(e) => setDb(Number(e.target.value))} onFocus={loadDbs}>
            {Array.from({ length: Math.max(dbs?.count ?? 16, db + 1) }, (_, n) => (
              <option key={n} value={n}>
                {n}
                {keysIn(n) != null ? ` — ${keysIn(n)} chiavi` : ""}
              </option>
            ))}
          </select>
        </label>
        {TABS.filter((t) => t.id !== "queues" || hasQueues || tab === "queues").map((t) => (
          <button
            key={t.id}
            className={`flex items-center gap-1.5 rounded-md px-2.5 py-1 ${tab === t.id ? "bg-white shadow-sm dark:bg-zinc-800" : "text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800"}`}
            onClick={() => setTab(t.id)}
          >
            <t.icon className="size-3.5" /> {t.label}
          </button>
        ))}
        <div className="flex-1" />
        <HelpButton topic={`redis#${({ keys: "chiavi", memory: "memoria", queues: "code-laravel", pubsub: "pub-sub", console: "console", server: "server", monitor: "monitor" } as Record<string, string>)[tab]}`} />
      </div>
      {error && <div className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</div>}
      {/* Panels stay mounted so console history and the monitor survive tab switches. */}
      <div className="relative min-h-0 flex-1">
        <div className={`absolute inset-0 ${tab === "keys" ? "" : "hidden"}`}>
          <KeyBrowser key={db} conn={conn} db={db} onChanged={loadDbs} focusKey={focusKey} />
        </div>
        <div className={`absolute inset-0 ${tab === "memory" ? "" : "hidden"}`}>
          <MemoryView
            key={db}
            conn={conn}
            db={db}
            onOpenKey={(k) => {
              setFocusKey({ ...k });
              setTab("keys");
            }}
          />
        </div>
        <div className={`absolute inset-0 ${tab === "queues" ? "" : "hidden"}`}>{tab === "queues" && <LaravelQueuesView conn={conn} db={db} />}</div>
        <div className={`absolute inset-0 ${tab === "pubsub" ? "" : "hidden"}`}>
          <PubSubView conn={conn} />
        </div>
        <div className={`absolute inset-0 ${tab === "console" ? "" : "hidden"}`}>
          <Console conn={conn} db={db} onSelect={setDb} />
        </div>
        <div className={`absolute inset-0 ${tab === "server" ? "" : "hidden"}`}>
          {tab === "server" && <ServerInfo conn={conn} />}
        </div>
        <div className={`absolute inset-0 ${tab === "monitor" ? "" : "hidden"}`}>
          <Monitor conn={conn} />
        </div>
      </div>
    </div>
  );
}
