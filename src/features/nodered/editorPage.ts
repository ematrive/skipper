/** The web page of a Node-RED resource's editor (see NodeRedView), removed with the resource. */
import type { ConnectionConfig } from "../../lib/api";
import { forgetWebPage, reloadWebPages, webApi } from "../../lib/webpages";

export async function removeEditorPage(c: ConnectionConfig) {
  if (c.kind !== "nodered") return;
  const port = c.nodered?.localPort ?? 0;
  const re = new RegExp(`^https?://127\\.0\\.0\\.1:${port}(/|$)`);
  const pages = (await webApi.list().catch(() => [])).filter((p) => p.resourceId === c.id || (!p.resourceId && p.serverId === c.serverId && re.test(p.url)));
  for (const p of pages) {
    await webApi.remove(p.id).catch(() => {});
    forgetWebPage(p.id);
  }
  if (pages.length) await reloadWebPages();
}
