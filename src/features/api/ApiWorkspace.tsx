/**
 * API, tool of the server: a collection of HTTP requests in folders (like Insomnia), sent
 * from this computer directly or through the server's SSH tunnel. Edits are saved as you
 * type; each saved request keeps its last responses.
 */
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { Activity, ChevronDown, ChevronRight, Folder, FolderPlus, Import, Plus, Search, Settings2, Users, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { errMsg, type ConnectionConfig, type ServerConfig } from "../../lib/api";
import { usePaneSize } from "../../lib/colwidths";
import { useMonitor } from "../../lib/monitor";
import { TEAM_SYNCED } from "../team/team";
import { ContextMenu, type MenuItem } from "../../lib/ContextMenu";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { confirmProd } from "../../lib/prodConfirm";
import { fsApi } from "../files/fsApi";
import { HelpButton } from "../help/HelpButton";
import { EnvDialog, FolderDialog } from "./ApiDialogs";
import { API_CHANGED, apiApi, effective, methodColor, newRequest, type ApiItem, type EnvItem, type FolderData, type FolderItem, type HistoryEntry, type RequestData, type RequestItem } from "./apiClient";
import { parseCurl, toCurl } from "./curl";
import { laravelItems, parseImport } from "./importers";
import { laravelApps, type LaravelApp } from "../laravel/apps";
import { HistoryBanner, RequestEditor, type RunState } from "./RequestEditor";
import { notify } from "../../lib/notify";

const store = {
  get: (k: string) => {
    try {
      return localStorage.getItem(k);
    } catch {
      return null;
    }
  },
  set: (k: string, v: string | null) => {
    try {
      if (v === null) localStorage.removeItem(k);
      else localStorage.setItem(k, v);
    } catch {
      /* not remembered */
    }
  },
};

const authLabel = (a: FolderData["auth"]) => (!a || a.type === "inherit" ? null : a.type === "none" ? "nessuna" : a.type === "apikey" ? "API key" : a.type === "bearer" ? "bearer" : "basic");
const SHORT: Record<string, string> = { DELETE: "DEL", OPTIONS: "OPT", PATCH: "PTCH" };

/** Workspace sending API_CHANGED now (the event is synchronous): it does not reload itself. */
let announcing = "";
/** Items saved here: the other workspaces of the same server reload them (see the API_CHANGED listener). */
function announceApi(sid: string, from: string) {
  announcing = from;
  try {
    window.dispatchEvent(new CustomEvent(API_CHANGED, { detail: sid }));
  } finally {
    announcing = "";
  }
}

export function ApiWorkspace({ server, resources = [], goto }: { server: ServerConfig; resources?: ConnectionConfig[]; goto?: { requestId?: string; n: number } | null }) {
  const apps = useMemo(() => laravelApps(server, resources), [server, resources]);
  const sid = server.id;
  const hasSsh = !!server.ssh;
  const [items, setItems] = useState<ApiItem[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [sel, setSel] = useState<string | null>(() => store.get(`api:sel:${sid}`));
  const [envId, setEnvId] = useState<string | null>(() => store.get(`api:env:${sid}`));
  const [filter, setFilter] = useState("");
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [runs, setRuns] = useState<Record<string, RunState>>({});
  const [histVer, setHistVer] = useState(0);
  const [shownEntry, setShownEntry] = useState<HistoryEntry | null>(null);
  const [envDialog, setEnvDialog] = useState(false);
  const [folderDialog, setFolderDialog] = useState<FolderItem | null>(null);
  const [busy, setBusy] = useState(false);
  const treePane = usePaneSize("api:tree", { def: 260, min: 160, max: 600 });
  const me = useMemo(() => crypto.randomUUID(), []);

  useEffect(() => {
    apiApi.items(sid).then(
      (l) => {
        setItems(l);
        setLoaded(true);
      },
      (e) => setError(errMsg(e)),
    );
  }, [sid]);
  // A colleague's changes arrive with the team sync; items being edited here stay as they are.
  useEffect(() => {
    const reload = () =>
      void apiApi.items(sid).then((l) => setItems(l.map((it) => latest.current.get(it.id) ?? it)), () => {});
    window.addEventListener(TEAM_SYNCED, reload);
    // Saved elsewhere (Dashboard), or merged with a colleague's version while publishing.
    const changed = (e: Event) => (e as CustomEvent<string>).detail === sid && announcing !== me && reload();
    window.addEventListener(API_CHANGED, changed);
    const errs = listen<string>("api:share-error", (e) => setShareError(e.payload));
    const ok = listen<string>("api:shared", (e) => {
      if (e.payload !== sid) return;
      setShareError(null);
      reload();
    });
    return () => {
      window.removeEventListener(TEAM_SYNCED, reload);
      window.removeEventListener(API_CHANGED, changed);
      void errs.then((f) => f()).catch(() => {});
      void ok.then((f) => f()).catch(() => {});
    };
  }, [sid, me]);
  const [shareError, setShareError] = useState<string | null>(null);
  const mon = useMonitor();
  useEffect(() => store.set(`api:sel:${sid}`, sel), [sid, sel]);
  useEffect(() => store.set(`api:env:${sid}`, envId), [sid, envId]);
  useEffect(() => {
    if (goto?.requestId) setSel(goto.requestId);
  }, [goto]);

  const folders = useMemo(() => items.filter((i): i is FolderItem => i.kind === "folder"), [items]);
  const requests = useMemo(() => items.filter((i): i is RequestItem => i.kind === "request"), [items]);
  const envs = useMemo(() => items.filter((i): i is EnvItem => i.kind === "env").sort((a, b) => a.data.sort - b.data.sort), [items]);
  const folderMap = useMemo(() => new Map(folders.map((f) => [f.id, f.data])), [folders]);
  const current = requests.find((r) => r.id === sel) ?? null;
  useEffect(() => {
    if (envId && loaded && !envs.some((e) => e.id === envId)) setEnvId(null);
  }, [envId, envs, loaded]);

  // ---------- saving (debounced per item) ----------
  const timers = useRef(new Map<string, number>());
  const latest = useRef(new Map<string, ApiItem>());
  const flush = useCallback((id: string) => {
    const it = latest.current.get(id);
    timers.current.delete(id);
    latest.current.delete(id);
    // Then the other copy of this server («Affianca») reads it again instead of saving its stale one over it.
    if (it) apiApi.save([it]).then(() => announceApi(sid, me), (e) => notify(errMsg(e), "err"));
  }, [sid, me]);
  useEffect(
    () => () => {
      for (const id of [...timers.current.keys()]) {
        window.clearTimeout(timers.current.get(id));
        flush(id);
      }
    },
    [flush],
  );
  const update = (id: string, patch: Partial<RequestData> | Partial<FolderData>, now = false) => {
    setItems((list) =>
      list.map((it) => {
        if (it.id !== id) return it;
        const next = { ...it, data: { ...it.data, ...patch } } as ApiItem;
        latest.current.set(id, next);
        window.clearTimeout(timers.current.get(id));
        timers.current.set(id, window.setTimeout(() => flush(id), now ? 0 : 500));
        return next;
      }),
    );
  };
  const addItems = async (list: ApiItem[]) => {
    const saved = await apiApi.save(list);
    announceApi(sid, me);
    setItems((cur) => [...cur.filter((c) => !saved.some((s) => s.id === c.id)), ...saved]);
    return saved;
  };

  // ---------- tree ----------
  const children = useMemo(() => {
    const m = new Map<string | null, ApiItem[]>();
    for (const it of [...folders, ...requests]) {
      const p = it.data.parentId && folderMap.has(it.data.parentId) ? it.data.parentId : null;
      if (!m.has(p)) m.set(p, []);
      m.get(p)!.push(it);
    }
    for (const l of m.values()) l.sort((a, b) => (a.kind === b.kind ? a.data.sort - b.data.sort || a.data.name.localeCompare(b.data.name) : a.kind === "folder" ? -1 : 1));
    return m;
  }, [folders, requests, folderMap]);
  const descendants = (id: string): string[] => (children.get(id) ?? []).flatMap((c) => [c.id, ...(c.kind === "folder" ? descendants(c.id) : [])]);
  const nextSort = (parentId: string | null) => Math.max(0, ...(children.get(parentId) ?? []).map((c) => c.data.sort)) + 1;
  const q = filter.trim().toLowerCase();
  const matches = (r: RequestItem) => !q || r.data.name.toLowerCase().includes(q) || r.data.url.toLowerCase().includes(q) || r.data.method.toLowerCase() === q;
  const visible = useMemo(() => {
    if (!q) return null;
    const s = new Set<string>();
    for (const r of requests.filter(matches)) {
      s.add(r.id);
      for (let p = r.data.parentId; p && folderMap.has(p) && !s.has(p); p = folderMap.get(p)!.parentId) s.add(p);
    }
    return s;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [q, requests, folderMap]);

  // ---------- actions ----------
  const createRequest = async (parentId: string | null, over: Partial<RequestData> = {}) => {
    const [r] = await addItems([{ id: "", serverId: sid, kind: "request", data: newRequest(parentId, nextSort(parentId), over) }]);
    if (parentId && folderMap.get(parentId)?.collapsed) update(parentId, { collapsed: false }, true);
    setSel(r.id);
    setShownEntry(null);
  };
  const createFolder = async (parentId: string | null) => {
    const v = await formDialog({ title: "Nuova cartella", fields: [{ name: "name", label: "Nome", placeholder: "es. Ordini" }], confirmLabel: "Crea" });
    if (!v?.name.trim()) return;
    await addItems([{ id: "", serverId: sid, kind: "folder", data: { name: v.name.trim(), parentId, sort: nextSort(parentId) } }]);
  };
  const rename = async (it: ApiItem) => {
    const v = await formDialog({ title: "Rinomina", fields: [{ name: "name", label: "Nome", value: it.data.name }], confirmLabel: "Rinomina" });
    if (v?.name.trim()) update(it.id, { name: v.name.trim() }, true);
  };
  const duplicate = async (r: RequestItem) => {
    const [c] = await addItems([{ ...r, id: "", data: { ...structuredClone(r.data), name: `${r.data.name} (copia)`, sort: r.data.sort + 0.5 } }]);
    setSel(c.id);
  };
  const remove = async (it: ApiItem) => {
    const ids = it.kind === "folder" ? [it.id, ...descendants(it.id)] : [it.id];
    const n = ids.filter((id) => requests.some((r) => r.id === id)).length;
    const ok = await confirmDialog({
      title: it.kind === "folder" ? "Elimina la cartella" : "Elimina la richiesta",
      body: it.kind === "folder" ? `Eliminare «${it.data.name}» con ${n} richieste e le loro cronologie?` : `Eliminare «${it.data.name}» e la sua cronologia?`,
      confirmLabel: "Elimina",
      danger: true,
    });
    if (!ok) return;
    await apiApi.remove(ids);
    announceApi(sid, me);
    setItems((l) => l.filter((x) => !ids.includes(x.id)));
    if (sel && ids.includes(sel)) setSel(null);
  };
  const copyCurl = async (r: RequestItem, mask: boolean) => {
    try {
      const resolved = await apiApi.resolve(envId, effective(r.data, folderMap), mask);
      await navigator.clipboard.writeText(toCurl(resolved));
      notify(mask ? "Comando curl copiato (variabili segrete lasciate come {{nome}})." : "Comando curl copiato, segreti compresi.");
    } catch (e) {
      notify(errMsg(e), "err");
    }
  };
  const move = (id: string, parentId: string | null, before?: ApiItem) => {
    if (id === parentId || (parentId && descendants(id).includes(parentId))) return;
    const it = items.find((i) => i.id === id);
    if (!it) return;
    let sort = nextSort(parentId);
    if (before && before.kind === it.kind) {
      const sibs = (children.get(parentId) ?? []).filter((s) => s.kind === it.kind && s.id !== id);
      const i = sibs.findIndex((s) => s.id === before.id);
      const prev = i > 0 ? sibs[i - 1].data.sort : before.data.sort - 1;
      sort = (prev + before.data.sort) / 2;
    }
    update(id, { parentId, sort }, true);
    if (parentId && folderMap.get(parentId)?.collapsed) update(parentId, { collapsed: false }, true);
  };

  // Production: methods that may change data ask once per request, while this view stays open.
  const confirmed = useRef(new Set<string>());
  const send = async () => {
    if (!current) return;
    const id = current.id;
    const m = current.data.method.toUpperCase();
    if (server.production && !["GET", "HEAD", "OPTIONS"].includes(m) && !confirmed.current.has(id)) {
      const ok = await confirmProd({
        action: `Inviare «${current.data.name || current.data.url}»`,
        target: server.name,
        detail: `${m} ${current.data.url}\n\nQuesta chiamata può modificare dati. Non lo chiedo più per questa richiesta finché resta aperta. Finisce nel Registro produzione.`,
        button: "Invia",
      });
      if (!ok) return;
      confirmed.current.add(id);
    }
    const runId = crypto.randomUUID();
    setShownEntry(null);
    setRuns((r) => ({ ...r, [id]: { resp: r[id]?.resp ?? null, error: null, runId } }));
    try {
      const resp = await apiApi.send(sid, envId, effective(current.data, folderMap), id, runId);
      setRuns((r) => ({ ...r, [id]: { resp, error: null, runId: null } }));
      setHistVer((v) => v + 1);
    } catch (e) {
      setRuns((r) => ({ ...r, [id]: { resp: r[id]?.resp ?? null, error: errMsg(e), runId: null } }));
    }
  };
  const cancel = () => {
    const run = current && runs[current.id];
    if (run?.runId) void apiApi.cancel(run.runId);
  };

  // ---------- imports ----------
  const importCurl = async (parentId: string | null) => {
    const v = await formDialog({ title: "Importa da curl", body: "Incolla un comando curl (anche «Copia come cURL» del browser).", fields: [{ name: "cmd", label: "Comando", multiline: true, placeholder: "curl https://…" }], confirmLabel: "Importa" });
    if (!v?.cmd.trim()) return;
    try {
      const d = parseCurl(v.cmd, newRequest(parentId, nextSort(parentId)));
      const path = d.url.replace(/^\w+:\/\/[^/]+/, "") || "/";
      await createRequest(parentId, { ...d, name: `${d.method} ${path}`.slice(0, 80) });
    } catch (e) {
      notify(errMsg(e), "err");
    }
  };
  const importFile = async () => {
    const path = await openDialog({ multiple: false, directory: false, filters: [{ name: "Insomnia, Postman, OpenAPI", extensions: ["json", "yaml", "yml"] }] });
    if (typeof path !== "string") return;
    setBusy(true);
    try {
      const file = await fsApi.readText("local", path, 30 * 1024 * 1024);
      const name = path.split("/").pop()!.replace(/\.(json|ya?ml)$/i, "");
      const imp = parseImport(file.text, sid, name);
      await addItems(imp.items);
      const newEnv = imp.items.find((i) => i.kind === "env");
      if (newEnv && !envId) setEnvId(newEnv.id);
      const n = imp.items.filter((i) => i.kind === "request").length;
      notify(`${imp.format}: importate ${n} richieste${newEnv ? " e un ambiente" : ""}.`);
    } catch (e) {
      notify(`Importazione non riuscita: ${errMsg(e)}`, "err");
    } finally {
      setBusy(false);
    }
  };
  /** Routes of an app: the first in «Rotte Laravel», the others in «Rotte Laravel · name». */
  const importOne = async (app?: LaravelApp): Promise<string> => {
    const { routes, appUrl } = await apiApi.laravelRoutes(sid, app?.path);
    const folderName = app && app !== apps[0] ? `Rotte Laravel · ${app.name}` : "Rotte Laravel";
    const envName = app && app !== apps[0] ? `Laravel ${app.name} (APP_URL)` : "Laravel (APP_URL)";
    let root = folders.find((f) => !f.data.parentId && f.data.name === folderName);
    const fresh: ApiItem[] = [];
    if (!root) {
      root = { id: crypto.randomUUID(), serverId: sid, kind: "folder", data: { name: folderName, parentId: null, sort: nextSort(null) } };
      fresh.push(root);
    }
    const under = new Set([root.id, ...descendants(root.id)]);
    const { items: made, skipped } = laravelItems(routes, sid, root.id, {
      folders: folders.filter((f) => under.has(f.id)),
      requests: requests.filter((r) => under.has(r.id)).map((r) => r.data),
    });
    fresh.push(...made);
    let env: EnvItem | undefined;
    if (appUrl && (app && app !== apps[0] ? !envs.some((e) => e.data.name === envName) : !envs.some((e) => e.data.vars.some((v) => v.key === "base_url")))) {
      env = { id: crypto.randomUUID(), serverId: sid, kind: "env", data: { name: envName, vars: [{ key: "base_url", value: appUrl.replace(/\/$/, ""), enabled: true }], sort: Date.now() } };
      fresh.push(env);
    }
    if (fresh.length) await addItems(fresh);
    if (env && !envId) setEnvId(env.id);
    const n = made.filter((i) => i.kind === "request").length;
    return `${n} nuove richieste${skipped ? `, ${skipped} già presenti` : ""}${env ? `; ambiente con base_url = ${appUrl}` : ""}`;
  };
  /** One app, or every app one after the other («Rotte di tutte le app»), with one notice at the end. */
  const importLaravel = async (which: (LaravelApp | undefined)[]) => {
    setBusy(true);
    setError(null);
    const done: string[] = [];
    const failed: string[] = [];
    for (const a of which) {
      const name = which.length > 1 && a ? `${a.name}: ` : "";
      try {
        done.push(name + (await importOne(a)));
      } catch (e) {
        failed.push(name + errMsg(e));
      }
    }
    setBusy(false);
    if (done.length) notify(`Rotte Laravel: ${done.join(" · ")}.`);
    if (failed.length) notify(failed.join(" · "), "err");
  };
  const importMenu = (e: React.MouseEvent, parentId: string | null = null) =>
    setMenu({
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: "Da curl…", hint: "Incolla un comando curl", onClick: () => void importCurl(parentId) },
        { label: "Da file Insomnia, Postman o OpenAPI…", hint: "Export di Insomnia (v4), collection di Postman (v2), specifica OpenAPI/Swagger in JSON o YAML", onClick: () => void importFile() },
        ...(apps.length > 1 && hasSsh
          ? [
              ...apps.map((a) => ({ label: `Rotte dell'app Laravel «${a.name}»`, hint: `php artisan route:list in ${a.path}`, onClick: () => void importLaravel([a]) })),
              { label: "Rotte di tutte le app", hint: `Una dopo l'altra: ${apps.map((a) => a.name).join(", ")}`, onClick: () => void importLaravel(apps) },
            ]
          : [
              {
                label: "Rotte dell'app Laravel",
                disabled: !hasSsh || !apps.length,
                hint: hasSsh ? (apps[0] ? `php artisan route:list in ${apps[0].path}` : "Imposta il percorso dell'app nel server") : "Serve un server SSH",
                onClick: () => void importLaravel([apps[0]]),
              },
            ]),
      ],
    });

  // ---------- context menus ----------
  const rowMenu = (e: React.MouseEvent, it: ApiItem) => {
    e.preventDefault();
    const items: MenuItem[] =
      it.kind === "folder"
        ? [
            { label: "Nuova richiesta", onClick: () => void createRequest(it.id) },
            { label: "Nuova cartella…", onClick: () => void createFolder(it.id) },
            { label: "Importa qui da curl…", onClick: () => void importCurl(it.id) },
            "sep",
            { label: "Header e autenticazione…", hint: "Valgono per tutte le richieste della cartella", onClick: () => setFolderDialog(it) },
            { label: "Rinomina…", onClick: () => void rename(it) },
            { label: "Sposta nella radice", disabled: !it.data.parentId, onClick: () => move(it.id, null) },
            "sep",
            { label: "Elimina…", onClick: () => void remove(it) },
          ]
        : it.kind === "request"
          ? [
              { label: "Copia come curl", hint: "Variabili risolte, segreti lasciati come {{nome}}", onClick: () => void copyCurl(it, true) },
              { label: "Copia come curl con i segreti", onClick: () => void copyCurl(it, false) },
              "sep",
              { label: "Duplica", onClick: () => void duplicate(it) },
              { label: "Rinomina…", onClick: () => void rename(it) },
              { label: "Sposta nella radice", disabled: !it.data.parentId, onClick: () => move(it.id, null) },
              "sep",
              { label: "Elimina…", onClick: () => void remove(it) },
            ]
          : [];
    setMenu({ x: e.clientX, y: e.clientY, items });
  };

  // ---------- drag to move (pointer based, inside the tree) ----------
  const drag = useRef<{ id: string; x: number; y: number; on: boolean; pane: Element | null } | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);
  // Only in this tree: the other pane of «Affianca» may show another API tree.
  const targetAt = (x: number, y: number, pane: Element | null) => {
    const t = (document.elementFromPoint(x, y) as HTMLElement | null)?.closest<HTMLElement>("[data-api-row], [data-api-root]");
    return t && t.closest("[data-pane-box]") === pane ? t : null;
  };
  const onRowPointerDown = (e: React.PointerEvent, id: string) => {
    if (e.button !== 0) return;
    drag.current = { id, x: e.clientX, y: e.clientY, on: false, pane: e.currentTarget.closest("[data-pane-box]") };
    const moveH = (ev: PointerEvent) => {
      const d = drag.current;
      if (!d) return;
      if (!d.on && Math.hypot(ev.clientX - d.x, ev.clientY - d.y) > 5) {
        d.on = true;
        setDragging(d.id);
      }
      if (d.on) {
        const t = targetAt(ev.clientX, ev.clientY, d.pane);
        setOver(t?.dataset.apiRow ?? (t ? "__root" : null));
      }
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", moveH);
      window.removeEventListener("pointerup", up);
      const d = drag.current;
      drag.current = null;
      setDragging(null);
      setOver(null);
      if (!d?.on) return;
      const t = targetAt(ev.clientX, ev.clientY, d.pane);
      if (!t) return;
      const tid = t.dataset.apiRow;
      if (!tid) return move(d.id, null);
      const target = items.find((i) => i.id === tid);
      if (!target || target.id === d.id || target.kind === "env") return;
      if (target.kind === "folder") move(d.id, target.id);
      else move(d.id, target.data.parentId && folderMap.has(target.data.parentId) ? target.data.parentId : null, target);
    };
    window.addEventListener("pointermove", moveH);
    window.addEventListener("pointerup", up);
  };

  const renderRows = (parentId: string | null, depth: number): React.ReactNode[] =>
    (children.get(parentId) ?? [])
      .filter((it) => !visible || visible.has(it.id))
      .flatMap((it) => {
        const pad = { paddingLeft: 6 + depth * 14 };
        const dropOn = over === it.id && dragging !== it.id;
        if (it.kind === "folder") {
          const open = !!visible || !it.data.collapsed;
          const auth = authLabel(it.data.auth);
          return [
            <div
              key={it.id}
              data-api-row={it.id}
              className={`flex cursor-default items-center gap-1 rounded py-1 pr-1.5 select-none hover:bg-zinc-100 dark:hover:bg-zinc-800 ${dropOn ? "ring-2 ring-sky-500 ring-inset" : ""} ${dragging === it.id ? "opacity-40" : ""}`}
              style={pad}
              onPointerDown={(e) => onRowPointerDown(e, it.id)}
              onClick={() => update(it.id, { collapsed: open }, true)}
              onContextMenu={(e) => rowMenu(e, it)}
              title={`${it.data.name}${auth ? ` · auth ${auth}` : ""}${it.data.headers?.length ? ` · ${it.data.headers.length} header` : ""}`}
            >
              {open ? <ChevronDown className="size-3.5 shrink-0 text-zinc-400" /> : <ChevronRight className="size-3.5 shrink-0 text-zinc-400" />}
              <Folder className="size-3.5 shrink-0 text-zinc-400" />
              <span className="min-w-0 flex-1 truncate">{it.data.name}</span>
              {auth && <span className="text-[10px] text-zinc-400">{auth}</span>}
            </div>,
            ...(open ? renderRows(it.id, depth + 1) : []),
          ];
        }
        if (it.kind !== "request") return [];
        const m = it.data.method.toUpperCase();
        return [
          <div
            key={it.id}
            data-api-row={it.id}
            className={`flex cursor-default items-center gap-1.5 rounded py-1 pr-1.5 select-none ${it.id === sel ? "bg-sky-100 dark:bg-sky-950" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"} ${dropOn ? "border-t-2 border-sky-500" : ""} ${dragging === it.id ? "opacity-40" : ""}`}
            style={{ paddingLeft: 6 + depth * 14 + 4 }}
            onPointerDown={(e) => onRowPointerDown(e, it.id)}
            onClick={() => {
              setSel(it.id);
              setShownEntry(null);
            }}
            onContextMenu={(e) => rowMenu(e, it)}
            title={`${m} ${it.data.url}`}
          >
            <span className={`w-9 shrink-0 font-mono text-[10px] font-bold ${methodColor(m)}`}>{SHORT[m] ?? m}</span>
            <span className="min-w-0 flex-1 truncate">{it.data.name}</span>
            {it.data.health?.enabled && (
              <Activity
                className={`size-3 shrink-0 ${({ ok: "text-emerald-500", warn: "text-amber-500", bad: "text-red-500" } as Record<string, string>)[mon?.entries[it.id]?.confirmed ?? mon?.entries[it.id]?.check.level ?? ""] ?? "text-zinc-400"}`}
                aria-label="Controllo di salute"
              />
            )}
            {runs[it.id]?.runId && <span className="size-1.5 shrink-0 animate-pulse rounded-full bg-sky-500" />}
          </div>,
        ];
      });

  // Header of folders above the current request, and the auth «dalla cartella» would use.
  const chain = useMemo(() => {
    const out: FolderData[] = [];
    for (let p = current?.data.parentId; p && folderMap.has(p) && out.length < 50; p = folderMap.get(p)!.parentId) out.unshift(folderMap.get(p)!);
    return out;
  }, [current, folderMap]);
  const inheritedAuth = authLabel([...chain].reverse().find((f) => f.auth && f.auth.type !== "inherit")?.auth) ?? "nessuna";
  const inheritedHeaders = chain.flatMap((f) => (f.headers ?? []).filter((h) => h.enabled && h.key.trim()));
  const parentAuthOf = (f: FolderItem) => {
    for (let p = f.data.parentId; p && folderMap.has(p); p = folderMap.get(p)!.parentId) {
      const a = authLabel(folderMap.get(p)!.auth);
      if (a) return a;
    }
    return "nessuna";
  };
  const run = current ? (shownEntry ? { resp: shownEntry.response, error: null, runId: null } : runs[current.id]) : undefined;

  return (
    <div
      className="flex h-full min-h-0"
      onKeyDownCapture={(e) => {
        if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && current) {
          e.preventDefault();
          e.stopPropagation();
          void send();
        }
      }}
    >
      <div className="relative flex shrink-0 flex-col border-r border-zinc-200 dark:border-zinc-800" style={{ width: treePane.size }}>
        {treePane.handle}
        <div className="space-y-1.5 border-b border-zinc-200 p-2 dark:border-zinc-800">
          <div className="flex items-center gap-1">
            <select className="field min-w-0 flex-1 py-0.5 text-xs" value={envId ?? ""} onChange={(e) => setEnvId(e.target.value || null)} title="Ambiente: da dove prendono il valore le variabili {{nome}}">
              <option value="">Nessun ambiente</option>
              {envs.map((e) => (
                <option key={e.id} value={e.id}>
                  {e.data.name}
                </option>
              ))}
            </select>
            <button className="btn px-1.5 py-0.5" onClick={() => setEnvDialog(true)} title="Ambienti e variabili">
              <Settings2 className="size-3.5" />
            </button>
            <HelpButton topic="api" />
          </div>
          <div className="flex items-center gap-1">
            <button className="btn flex-1 justify-center px-1.5 py-0.5 text-xs" onClick={() => void createRequest(null)} title="Nuova richiesta nella radice (tasto destro su una cartella per crearla lì)">
              <Plus className="size-3.5" /> Richiesta
            </button>
            <button className="btn px-1.5 py-0.5" onClick={() => void createFolder(null)} title="Nuova cartella">
              <FolderPlus className="size-3.5" />
            </button>
            <button className="btn px-1.5 py-0.5" onClick={(e) => importMenu(e)} disabled={busy} title="Importa da curl, Insomnia, Postman, OpenAPI o dalle rotte Laravel">
              <Import className="size-3.5" />
            </button>
          </div>
          {server.share && (
            <p className={`flex items-center gap-1 text-[11px] ${shareError ? "text-amber-600" : "text-zinc-500"}`} title={shareError ?? "Richieste, cartelle e ambienti (anche i valori segreti) arrivano ai colleghi con il server. Cronologia e controlli di salute restano tuoi."}>
              <Users className="size-3" /> {shareError ? "Modifiche non ancora inviate al team: riprovo alla prossima sincronizzazione" : "Condivise con il team"}
            </p>
          )}
          <div className="relative">
            <Search className="absolute top-1.5 left-2 size-3.5 text-zinc-400" />
            <input className="field py-0.5 pl-7 text-xs" placeholder="filtra per nome, indirizzo o metodo" value={filter} onChange={(e) => setFilter(e.target.value)} />
          </div>
        </div>
        <div data-api-root className={`min-h-0 flex-1 overflow-auto p-1 text-xs ${over === "__root" ? "bg-sky-50 dark:bg-sky-950/30" : ""}`} onContextMenu={(e) => {
          if ((e.target as HTMLElement).closest("[data-api-row]")) return;
          e.preventDefault();
          setMenu({ x: e.clientX, y: e.clientY, items: [{ label: "Nuova richiesta", onClick: () => void createRequest(null) }, { label: "Nuova cartella…", onClick: () => void createFolder(null) }, { label: "Importa…", onClick: () => importMenu(e) }] });
        }}>
          {renderRows(null, 0)}
          {loaded && !requests.length && !folders.length && (
            <div className="space-y-2 p-2 text-zinc-500">
              <p>Nessuna richiesta salvata per {server.name}.</p>
              <p>
                Crea una richiesta, incolla un comando curl nell'indirizzo, oppure importa una collezione
                {hasSsh && apps.length ? " o le rotte dell'app Laravel" : ""} con <Import className="inline size-3" />.
              </p>
            </div>
          )}
          {q && visible?.size === 0 && <p className="p-2 text-zinc-500">Nessuna richiesta trovata.</p>}
        </div>
      </div>

      <div className="flex min-w-0 flex-1 flex-col">
        {error && (
          <div className="flex shrink-0 items-start gap-2 px-3 py-1.5 text-xs select-text bg-red-50 text-red-800 dark:bg-red-950 dark:text-red-300">
            <span className="flex-1 whitespace-pre-wrap">{error}</span>
            <button
              onClick={() => {
                setError(null);
              }}
            >
              <X className="size-3.5" />
            </button>
          </div>
        )}
        {current ? (
          <>
            <div className="flex shrink-0 items-center gap-2 px-3 pt-2 text-xs text-zinc-500">
              {chain.map((f, i) => (
                <span key={i} className="truncate">
                  {f.name} ›
                </span>
              ))}
              <input className="min-w-0 flex-1 rounded border border-transparent bg-transparent px-1 py-0.5 font-medium text-zinc-800 hover:border-zinc-300 focus:border-sky-500 focus:outline-none dark:text-zinc-200 dark:hover:border-zinc-700" value={current.data.name} onChange={(e) => update(current.id, { name: e.target.value })} title="Nome della richiesta" />
            </div>
            <div className="min-h-0 flex-1">
              <RequestEditor
                key={current.id}
                id={current.id}
                data={current.data}
                onChange={(d) => update(current.id, d)}
                run={run}
                onSend={() => void send()}
                onCancel={cancel}
                hasSsh={hasSsh}
                inheritedAuth={inheritedAuth}
                inheritedHeaders={inheritedHeaders}
                historyVersion={histVer}
                onShowEntry={setShownEntry}
                envs={envs.map((e) => ({ id: e.id, name: e.data.name }))}
                envId={envId}
                agents={!!server.agents && hasSsh}
                banner={
                  shownEntry && (
                    <HistoryBanner
                      entry={shownEntry}
                      onClose={() => setShownEntry(null)}
                      onRestore={() => {
                        const { method, url, params, headers, body, auth, via, timeoutMs, followRedirects, tlsInsecure } = shownEntry.request;
                        update(current.id, { method, url, params, headers, body, auth, via, timeoutMs, followRedirects, tlsInsecure }, true);
                        notify("Richiesta ripristinata dalla cronologia. Gli header delle cartelle ora sono anche nella richiesta: toglili se non servono.", "info");
                      }}
                    />
                  )
                }
              />
            </div>
          </>
        ) : (
          <div className="flex flex-1 items-center justify-center p-6 text-center text-sm text-zinc-500">
            <div className="max-w-md space-y-2">
              <p>Scegli una richiesta a sinistra o creane una nuova.</p>
              <p className="text-xs">
                {hasSsh
                  ? "Le richieste partono da questo computer attraverso il tunnel SSH del server: «localhost» è il server stesso. Nelle Opzioni di una richiesta puoi farla partire direttamente."
                  : "Le richieste partono direttamente da questo computer."}
              </p>
            </div>
          </div>
        )}
      </div>
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
      {envDialog && (
        <EnvDialog
          serverId={sid}
          envs={envs}
          selected={envId}
          onClose={() => setEnvDialog(false)}
          onSaved={(saved, select) => {
            setItems((l) => [...l.filter((i) => i.kind !== "env"), ...saved]);
            setEnvId(select);
            setEnvDialog(false);
          }}
        />
      )}
      {folderDialog && (
        <FolderDialog
          folder={folderDialog}
          parentAuth={parentAuthOf(folderDialog)}
          onClose={() => setFolderDialog(null)}
          onSave={(d) => {
            update(folderDialog.id, { name: d.name.trim() || folderDialog.data.name, headers: (d.headers ?? []).filter((h) => h.key.trim()), auth: d.auth }, true);
            setFolderDialog(null);
          }}
        />
      )}
    </div>
  );
}
