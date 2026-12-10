/** «Tunnel» box of a server's Panoramica: each device with its switch and «Apri», at a glance. */
import { useState } from "react";
import { AppWindow, Copy, ExternalLink, Loader2, Power } from "lucide-react";
import type { ServerConfig } from "../../lib/api";
import { addressOf, copyAddress, ensureOn, isOn, isWeb, openInBrowser, openInSkipper, tunnelApi, useActiveTunnels } from "../../lib/tunnels";

export function TunnelsSummary({ server, onOpen }: { server: ServerConfig; onOpen: () => void }) {
  const active = useActiveTunnels();
  const list = server.tunnels ?? [];
  const on = active.filter((t) => t.serverId === server.id).length;
  const [busy, setBusy] = useState<string | null>(null);
  const run = (id: string, f: () => Promise<unknown>) => {
    setBusy(id);
    void f().finally(() => setBusy(null));
  };
  return (
    <section>
      <div className="mb-2 flex items-center gap-2">
        <h2 className="font-semibold">Tunnel</h2>
        <span className="text-xs text-zinc-500">{on > 0 ? `${on} ${on === 1 ? "acceso" : "accesi"} su ${list.length}` : "device della rete del cliente, si accendono quando servono"}</span>
        <div className="flex-1" />
        <button className="btn" onClick={onOpen}>
          Gestisci
        </button>
      </div>
      <ul className="grid gap-2 sm:grid-cols-2">
        {list.map((t) => {
          const a = isOn(active, server.id, t.id);
          return (
            <li key={t.id} className="flex items-center gap-2 rounded-lg border border-zinc-200 bg-white px-2.5 py-2 dark:border-zinc-800 dark:bg-zinc-900/40">
              <button
                className={`flex size-6 shrink-0 items-center justify-center rounded-full border ${a ? "border-emerald-500 bg-emerald-500 text-white" : "border-zinc-300 text-zinc-400 hover:border-emerald-500 hover:text-emerald-600 dark:border-zinc-700"}`}
                title={a ? "Acceso: clic per spegnerlo" : "Spento: clic per accenderlo"}
                aria-pressed={!!a}
                disabled={busy === t.id}
                onClick={() => run(t.id, () => (a ? tunnelApi.stop(server.id, t.id) : ensureOn(server.id, t)))}
              >
                {busy === t.id ? <Loader2 className="size-3 animate-spin" /> : <Power className="size-3" />}
              </button>
              <div className="min-w-0 flex-1">
                <div className="truncate text-sm font-medium">{t.label || `${t.remoteHost}:${t.remotePort}`}</div>
                <div className="truncate text-xs text-zinc-500">{addressOf(t)}</div>
              </div>
              {isWeb(t.kind) ? (
                <>
                  <button className="rounded p-1 text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200" title="Apri dentro Skipper" disabled={busy === t.id} onClick={() => run(t.id, () => openInSkipper(server, t))}>
                    <AppWindow className="size-4" />
                  </button>
                  <button className="rounded p-1 text-zinc-400 hover:text-sky-600" title="Apri nel browser" disabled={busy === t.id} onClick={() => run(t.id, () => openInBrowser(server.id, t))}>
                    <ExternalLink className="size-4" />
                  </button>
                </>
              ) : (
                <button className="rounded p-1 text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200" title={`Copia ${addressOf(t)}`} onClick={() => void copyAddress(t)}>
                  <Copy className="size-4" />
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
