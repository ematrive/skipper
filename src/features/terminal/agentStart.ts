/** Starting an agent on the server: from the «Agente» button of the Terminale and from the server's menu in the sidebar. */
import { AGENT_NAMES, agentApi, type ConnectionConfig } from "../../lib/api";
import { confirmProd } from "../../lib/prodConfirm";

/** The agents that run on the server, in the order of the menus. */
export const SERVER_AGENTS = ["opencode", "codex", "claude"] as const;

/** Asks on production, then opens the access. Null: cancelled. The command goes to a new terminal of the server. */
export async function launchOnServer(conn: ConnectionConfig, agent: string) {
  const name = AGENT_NAMES[agent] ?? agent;
  // Before opening anything: a cancel leaves no session nor token behind.
  if (
    conn.production &&
    !(await confirmProd({
      action: `Avviare ${name}`,
      target: conn.name,
      detail: `${name} avrà accesso in sola lettura a database, Redis, MQTT e InfluxDB del server (quelli disponibili agli agenti). Ogni chiamata va nel registro produzione; i dati personali sono mascherati dove impostato.\n\nL'agente ha comunque la shell del server con i permessi dell'utente SSH.`,
      button: "Avvia l'agente",
    }))
  )
    return null;
  return agentApi.launch(conn.id, agent, conn.appPath);
}
