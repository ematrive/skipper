/**
 * The service running a Node-RED on its server (a systemd unit or a Docker container): the one
 * set in the resource, or the one found on the server when the editor opens (Node-RED of the
 * server itself, `127.0.0.1`). Its log and «Riavvia» in the editor's bar.
 */
import { useEffect, useState } from "react";
import { Loader2, RotateCw, ScrollText } from "lucide-react";
import { LogPanel } from "../sinlog/LogPanel";
import { dockerApi, noderedApi, sinlogApi, toAppError, type ConnectionConfig, type NodeRedService } from "../../lib/api";
import { confirmDialog } from "../../lib/dialog";
import { notify } from "../../lib/notify";
import { confirmProd } from "../../lib/prodConfirm";
import { withSudo } from "../sinlog/services";

const local = (host: string) => host === "127.0.0.1" || host === "localhost" || host === "::1";

export const serviceLabel = (s: NodeRedService) => (s.kind === "docker" ? `container ${s.name}` : s.name.replace(/\.service$/, ""));

export function useNodeRedService(conn: ConnectionConfig) {
  const set = conn.nodered?.service ?? null;
  const [found, setFound] = useState<NodeRedService | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    setFound(null);
    if (set || !conn.ssh || !local(conn.host)) return;
    let alive = true;
    noderedApi.detectService(conn.id, conn.port).then(
      (s) => alive && setFound(s),
      () => {},
    );
    return () => {
      alive = false;
    };
  }, [conn.id, conn.port, conn.host, conn.ssh, set]);
  const service = set ?? found;

  const restart = async () => {
    if (!service) return;
    const what = service.kind === "docker" ? `docker restart ${service.name}` : `systemctl restart ${service.name}, con sudo`;
    const note = "L'editor si riconnette da solo quando Node-RED è ripartito; i flussi si fermano per qualche secondo.";
    const ok = conn.production
      ? await confirmProd({ action: "Riavviare Node-RED", target: conn.name, detail: `${what}.\n\n${note}`, button: "Riavvia" })
      : await confirmDialog({ title: "Riavviare Node-RED?", body: `${what} su «${conn.serverName ?? conn.name}».\n\n${note}`, confirmLabel: "Riavvia", danger: false });
    if (!ok) return;
    setBusy(true);
    try {
      if (service.kind === "docker") await dockerApi.action(conn.id, [service.name], [service.name], "restart");
      else if ((await withSudo(conn, (pw, rem) => sinlogApi.serviceAction(conn.id, service.name, "restart", pw, rem))) === null) return;
      notify("Node-RED riavviato", "info");
    } catch (e) {
      notify(`Riavvio di Node-RED: ${toAppError(e).message}`, "err");
    } finally {
      setBusy(false);
    }
  };
  return { service, restart, busy };
}

/**
 * Node-RED does not answer (the resource did not connect): its service is reached over SSH all
 * the same, so its log and «Riavvia» are here, under the error.
 */
export function NodeRedOffline({ conn }: { conn: ConnectionConfig }) {
  const svc = useNodeRedService(conn);
  const [log, setLog] = useState(false);
  if (!svc.service) return null;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="mx-4 flex items-center gap-2 text-sm">
        <span className="flex-1 text-zinc-500">Node-RED gira come {serviceLabel(svc.service)}: guarda il log o riavvialo, poi Connetti.</span>
        <button className={`btn ${log ? "border-sky-500 text-sky-700 dark:text-sky-400" : ""}`} onClick={() => setLog((v) => !v)}>
          <ScrollText className="size-4" /> Log
        </button>
        <button className="btn" disabled={svc.busy || !!conn.readOnly} onClick={() => void svc.restart()}>
          {svc.busy ? <Loader2 className="size-4 animate-spin" /> : <RotateCw className="size-4" />} Riavvia
        </button>
      </div>
      {log && (
        <div className="mt-3 min-h-0 flex-1 border-t border-zinc-200 dark:border-zinc-800">
          <LogPanel conn={conn} source={svc.service.kind === "docker" ? { type: "docker", container: svc.service.name } : { type: "unit", unit: svc.service.name }} title={`Log di Node-RED · ${serviceLabel(svc.service)}`} onClose={() => setLog(false)} />
        </div>
      )}
    </div>
  );
}
