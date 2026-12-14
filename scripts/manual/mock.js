(() => {
  const s = (text) => ({ text });
  // «Note»: a to-do, a meeting and a note, dated around now.
  /** As versions.rs, in memory: a version of a note or text (not twice the same text in a row). */
  const mockVersion = (kind, itemId, title, body, reason, meta) => {
    const all = (window.__noteVersions ??= []);
    const last = [...all].reverse().find((v) => v.kind === kind && v.itemId === itemId);
    if (reason !== "deleted" && (!body.trim() || last?.body === body)) return false;
    all.push({ id: (window.__noteVersionId = (window.__noteVersionId ?? 0) + 1), kind, itemId, ts: Date.now(), reason, title: title || "", size: body.length, meta, body });
    return true;
  };
  const mockNewsCatalog = () => {
    const f = (name, lang) => ({ name, url: `https://example.com/${name.toLowerCase().replace(/\W+/g, "-")}/feed`, lang });
    return [
      { id: "tecnologia", group: "Tecnologia, AI e sviluppo", name: "Tecnologia", hint: "Es.: prodotti e aziende tech", feeds: [f("Tech Quotidiano", "it"), f("Gadget Lab", "en")] },
      { id: "ai", group: "Tecnologia, AI e sviluppo", name: "Intelligenza artificiale", hint: "Es.: modelli nuovi, strumenti per sviluppatori", feeds: [f("AI Weekly", "en"), f("Tech Quotidiano · AI", "it")] },
      { id: "sviluppo", group: "Tecnologia, AI e sviluppo", name: "Sviluppo software", hint: "Es.: PHP e Laravel, TypeScript, Rust", feeds: [f("Dev Digest", "en"), f("Il Giornale dello Sviluppo", "it")] },
      { id: "economia", group: "Economia e finanza", name: "Economia", hint: "Es.: lavoro, tasse, energia", feeds: [f("Economia Italia", "it")] },
      { id: "finanza", group: "Economia e finanza", name: "Finanza e mercati", hint: "Es.: titoli del FTSE MIB, banche ed energia; meno criptovalute", feeds: [f("Mercati Oggi", "it"), f("Finanza24", "it"), f("World Markets", "en")] },
      { id: "italia", group: "Attualità e normative", name: "Italia", hint: "Es.: politica ed economia", feeds: [f("Notizie Italia", "it")] },
      { id: "normativa", group: "Attualità e normative", name: "Normativa digitale", hint: "Es.: GDPR, NIS2, AI Act", feeds: [f("Diritto Digitale", "it")] },
    ];
  };
  // Notizie of the manual: invented outlets and headlines.
  const mockNews = () => {
    const cat = mockNewsCatalog();
    const mk = (c) => ({ id: "c-" + c.id, name: c.name, interests: c.id === "finanza" ? "Titoli del FTSE MIB, banche ed energia; meno criptovalute" : "", catalogId: c.id, feeds: c.feeds.map((f, i) => ({ ...f, id: `f-${c.id}-${i}`, enabled: true, okAt: new Date(Date.now() - 4 * 60_000).toISOString(), count: 20 })) });
    const cats = [mk(cat[1]), mk(cat[2]), mk(cat[4])];
    const h = (n) => new Date(Date.now() - n * 3600_000).toISOString();
    const it = (c, n, source, title, summary, hours, extra = {}) => ({ categoryId: "c-" + c, key: `example.com/n${n}`, url: `https://example.com/n${n}`, title, summary, source, published: h(hours), read: false, saved: false, also: [], relevance: null, fresh: false, ...extra });
    return {
      cats,
      digests: [],
      items: [
        it("finanza", 1, "Mercati Oggi", "Piazza Affari chiude in rialzo: le banche trascinano il FTSE MIB", "Seduta positiva per la Borsa di Milano, con i titoli bancari in testa dopo i conti del trimestre. In calo le utility con il prezzo del gas ai minimi del mese.", 0.5, { also: ["Finanza24"] }),
        it("finanza", 2, "Finanza24", "La banca centrale lascia i tassi invariati e rimanda a gennaio", "Nessuna sorpresa dalla riunione di politica monetaria: i tassi restano fermi e il comunicato lascia aperta la porta a un taglio a inizio anno.", 2),
        it("finanza", 3, "World Markets", "Gas prices fall to monthly low as mild weather persists", "European gas futures dropped for a third session, weighing on utility stocks across the region.", 4),
        it("finanza", 4, "Finanza24", "Due gruppi industriali alzano le stime per il 2027", "Ordini in crescita e margini migliori del previsto: le società rivedono al rialzo le previsioni sul prossimo esercizio.", 7, { read: true }),
        it("finanza", 10, "Crypto Daily", "Bitcoin, la criptovaluta torna sopra i centomila dollari", "Gli acquisti dei fondi riportano la criptovaluta sui massimi del mese.", 30),
        it("finanza", 11, "Finanza24", "Le banche italiane superano gli stress test europei", "Tutti gli istituti vigilati restano sopra le soglie minime di capitale.", 32, { read: true }),
        it("finanza", 5, "World Markets", "Wall Street opens flat ahead of jobs data", "Investors wait for Friday's payrolls report before taking new positions.", 9, { read: true }),
        it("ai", 6, "AI Weekly", "New open model tops coding benchmarks", "The release comes with weights under a permissive licence and a technical report on its training data.", 1.5, { fresh: true }),
        it("ai", 7, "Tech Quotidiano · AI", "AI Act: cosa cambia da gennaio per chi sviluppa software", "Le nuove regole europee sugli obblighi di trasparenza entrano nella fase successiva: ecco cosa devono fare le software house.", 3, { saved: true }),
        it("sviluppo", 8, "Dev Digest", "Laravel queues: new retry strategies explained", "A walkthrough of backoff, unique jobs and rate limiting in the latest release.", 5, { fresh: true }),
        it("sviluppo", 9, "Il Giornale dello Sviluppo", "TypeScript 6: le novità per i progetti grandi", "Compilazione più veloce e controlli più severi sui tipi: cosa cambia aggiornando.", 20, { read: true }),
      ],
    };
  };
  // As news::changed: the counts for the sidebar and the page.
  const newsChanged = () => {
    const n = (window.__news ??= mockNews());
    const unread = {};
    for (const i of n.items) if (!i.read && i.relevance !== 0) unread[i.categoryId] = (unread[i.categoryId] ?? 0) + 1;
    const payload = { unread, fresh: n.items.filter((i) => i.fresh && !i.read).length };
    setTimeout(() => (window.__ev?.["news:changed"] || []).forEach((h) => window.__cbs?.[h]?.({ event: "news:changed", id: 1, payload })), 0);
  };
  const mockNotes = () => {
    const at = (h, d = 0) => { const x = new Date(); x.setDate(x.getDate() + d); x.setHours(h, 0, 0, 0); return x.toISOString(); };
    const base = { pinned: false, done: false, remindAt: null, reminded: false, meetingAt: null, attendees: [], tags: [] };
    return [
      { ...base, id: "n1", kind: "todo", title: "Rinnovo contratto cliente B", pinned: true, tags: ["cliente B"], remindAt: at(10, 1), body: "- [x] preparare il preventivo\n- [ ] chiamare l'ufficio acquisti\n- [ ] mandare le condizioni via PEC\n\nScadenza contratto: **31 dicembre**.", createdAt: at(9, -2), updatedAt: at(9) },
      { ...base, id: "n2", kind: "meeting", title: "Stand-up progetto", tags: ["progetto"], meetingAt: at(9, 0).slice(0, 10) + "T09:30", attendees: ["Anna", "Luca", "Marco"], body: "## Ordine del giorno\n\n- rilascio 6.4\n- lentezza report su cliente C\n\n## Decisioni\n\n- rilascio giovedì dopo le 18\n\n## Azioni\n\n- [ ] Luca: indice su `jobs.created_at`\n- [x] Anna: avvisare il cliente", createdAt: at(9, -1), updatedAt: at(8) },
      { ...base, id: "n3", kind: "note", title: "", tags: ["backup"], body: "Backup cliente C\n\nIl dump notturno parte alle 2:00, dura circa 40 minuti. Se fallisce controllare lo spazio in `/var/backups`.", createdAt: at(15, -5), updatedAt: at(15, -5) },
    ];
  };
  const keys = [
    ["laravel_database_cache:settings", "string", -1],
    ["laravel_database_cache:user:12", "string", 3_500_000],
    ["laravel_database_queues:default", "list", -1],
    ["laravel_database_queues:default:reserved", "zset", -1],
    ["app:session:abc", "hash", 7_200_000],
    ["app:online", "set", -1],
    ["events", "stream", -1],
  ].map(([k, kind, ttl]) => ({ key: s(k), kind, ttlMs: ttl }));
  keys.push({ key: { text: "bin\\xff\\x00", hex: "62696eff00" }, kind: "string", ttlMs: -1 });
  keys.push({ key: s("laravel_cache:php"), kind: "string", ttlMs: 60000 });
  for (let i = 0; i < 40; i++) keys.push({ key: s(`app:job:${i}`), kind: "hash", ttlMs: -1 });
  const details = {
    "laravel_database_cache:settings": { type: "string", value: s('{"theme":"dark","big":12345678901234567890,"price":10.50,"customer":{"name":"Rossi Mario","address":{"city":"Milano","zip":"20100"}},"orders":[{"id":1,"city":"Roma"},{"id":2,"city":"Torino"}],"locale":"it","features":{"mqtt":true,"replica":false},"list":[1,2,3]}') },
    "app:session:abc": { type: "hash", cursor: "0", entries: [[s("user_id"), s("12")], [s("payload"), s('{"cart":[{"sku":"A1","qty":2}],"ip":"10.0.0.4"}')], [s("last_seen"), s("2026-11-05 20:31:00")]] },
    "laravel_database_queues:default": { type: "list", offset: 0, items: Array.from({ length: 5 }, (_, i) => s(`{"uuid":"${i}","job":"App\\\\Jobs\\\\SyncOrders","attempts":${i}}`)) },
    "laravel_database_queues:default:reserved": { type: "zset", offset: 0, members: [[s("job-1"), 1730838000], [s("job-2"), 1730838100.5]] },
    "events": { type: "stream", entries: [{ id: "1730838000000-0", fields: [[s("event"), s("login")], [s("user"), s("12")]] }] },
    "laravel_cache:php": { type: "string", value: s('a:3:{s:4:"nome";s:7:"perché";s:6:"utente";O:15:"App\\Models\\User":2:{s:5:"\u0000*\u0000id";i:12;s:5:"email";s:9:"a@b.it.it";}s:4:"tags";a:2:{i:0;s:1:"x";i:1;b:1;}}') },
    "app:online": { type: "set", cursor: "0", members: [s("12"), s("44"), s("91")] },
  };
  const info = `# Server\r\nredis_version:8.0.2\r\nuptime_in_seconds:950000\r\nrole:master\r\n# Clients\r\nconnected_clients:14\r\nblocked_clients:0\r\n# Memory\r\nused_memory:52428800\r\nused_memory_human:50.00M\r\nused_memory_peak_human:80.00M\r\nmaxmemory:0\r\nmaxmemory_human:0B\r\nmem_fragmentation_ratio:1.21\r\n# Persistence\r\nrdb_last_bgsave_status:ok\r\n# Stats\r\ninstantaneous_ops_per_sec:230\r\nkeyspace_hits:9000\r\nkeyspace_misses:1000\r\nevicted_keys:0\r\n# Replication\r\nconnected_slaves:0\r\n# Keyspace\r\ndb0:keys=48,expires=2,avg_ttl=0\r\ndb2:keys=5,expires=0,avg_ttl=0\r\n`;
  const conn = { id: "r1", name: "Demo Redis", kind: "redis", group: "demo", color: null, production: true, tags: [], host: "127.0.0.1", port: 6379, username: "", database: null, sqlitePath: null, redisDb: 0, ssh: { host: "demo.example", port: 22, user: "deploy", auth: { type: "agent" } }, notes: "" };
  const ssh = { host: "demo.example", port: 22, user: "deploy", auth: { type: "agent" } };
  const srv = (o) => ({ color: null, production: false, tags: [], notes: "", ssh, appPath: null, startPath: null, defaultResource: null, share: null, ...o });
  const servers = [
    srv({ id: "srvA", name: "demo produzione", group: "demo", production: true, agents: true, appPath: "/var/www/app", apps: [{ name: "magazzino", path: "/var/www/magazzino/current" }], defaultResource: "m1", notes: "**Referente:** Mario Rossi, 333 1234567\n\n- manutenzione il martedì dopo le 18\n- `queue:restart` dopo ogni deploy" }),
    srv({ id: "f1", name: "File server demo", group: "demo", startPath: "/var/www", ssh: { ...ssh, host: "files.example" } }),
    srv({ id: "srvC", name: "cliente C", group: "cliente C", ssh: { ...ssh, host: "cliente-c.example" }, tunnels: [
      { id: "t1", label: "Windows Remote Desktop VM OPC-UA", remoteHost: "192.168.1.12", remotePort: 3389, localPort: 3389, kind: "tcp" },
      { id: "t2", label: "Node-RED reparto", remoteHost: "192.168.1.69", remotePort: 1880, localPort: 11880, kind: "http" },
      { id: "t3", label: "Sensore RPM 30", remoteHost: "192.168.1.96", remotePort: 80, localPort: 1096, kind: "http" },
    ] }),
    srv({ id: "srvB", name: "Docker locale", group: "cliente B", ssh: null }),
  ];
  const resources = [
    { ...conn, serverId: "srvA" },
    { ...conn, serverId: "srvC", id: "o1", name: "Demo Oracle", kind: "oracle", port: 1521, username: "app", database: "ORCLPDB1" },
    { ...conn, serverId: "srvC", id: "s1", name: "Demo SQL Server", kind: "mssql", port: 1433, username: "sa", database: "erp" },
    { ...conn, serverId: "srvA", id: "m1", name: "Demo MySQL", kind: "mysql", port: 3306, username: "app", database: "app", tags: ["app"], notes: "solo lettura per il supporto" },
    { ...conn, serverId: "srvA", id: "m2", name: "Report", kind: "mysql", port: 3306, username: "report", database: "report", appPath: "/var/www/report" },
    { ...conn, serverId: "srvB", id: "x1", name: "MySQL", kind: "mysql", tags: ["app"] },
    { ...conn, serverId: "srvA", id: "q1", name: "Broker MQTT", kind: "mqtt", port: 1883, username: "app", redisDb: null, mqtt: { version: 5, clientId: "", keepalive: 60, cleanSession: true, tls: false, tlsInsecure: false, caPem: "", clientCertPem: "", clientKeyPem: "", lastWill: null } },
    { ...conn, serverId: "srvC", id: "v1", name: "Pannello reparto", kind: "vnc", host: "192.168.1.80", port: 5900, username: "", redisDb: null },
    { ...conn, serverId: "srvC", id: "w1", name: "PC ufficio", kind: "rdp", host: "192.168.1.50", port: 3389, username: "CLIENTE\\mario", redisDb: null },
    { ...conn, serverId: "srvA", id: "i1", name: "InfluxDB", kind: "influx", port: 8086, username: "", redisDb: null, influx: { org: "demo", https: false, tlsInsecure: false } },
  ];
  // InfluxDB: OEE of three machines every 5 minutes over the last 24 hours (fake data).
  const influxResult = (flux) => {
    const machines = [["M1", "presse", 78], ["M2", "presse", 64], ["M3", "torni", 88]].filter(([m]) => !/r\["macchina"\] ==/.test(flux) || flux.includes(`"${m}"`));
    const fields = ["oee", "oee_availability"].filter((f) => !/r\._field ==/.test(flux) || flux.includes(`"${f}"`));
    const now = Math.floor(Date.now() / 300000) * 300000;
    const columns = [["result", "string"], ["table", "long"], ["_start", "dateTime:RFC3339"], ["_stop", "dateTime:RFC3339"], ["_time", "dateTime:RFC3339"], ["_value", "double"], ["_field", "string"], ["_measurement", "string"], ["macchina", "string"], ["sezione", "string"], ["tipologia", "string"]].map(([name, typeName]) => ({ name, typeName }));
    const rows = [];
    const series = [];
    let t = 0;
    for (const f of fields) for (const [m, sez, base] of machines) {
      const start = rows.length;
      for (let i = 288; i >= 0; i--) {
        const ts = now - i * 300000;
        const h = new Date(ts).getHours();
        const shift = h >= 22 || h < 6 ? -18 : 0;
        const v = f === "oee" ? base + shift + 6 * Math.sin(i / 9 + base) + 3 * Math.cos(i / 3.1 + base) : Math.min(1, (base + shift + 12) / 100 + 0.03 * Math.sin(i / 7));
        rows.push(["mean", String(t), new Date(now - 86400000).toISOString(), new Date(now).toISOString(), new Date(ts).toISOString(), v.toFixed(3), f, "oeeDataPoint", m, sez, "rpm"]);
      }
      series.push({ key: [["_field", f], ["_measurement", "oeeDataPoint"], ["macchina", m], ["sezione", sez], ["tipologia", "rpm"]], start, end: rows.length, valueCol: 5, numeric: true });
      t++;
    }
    return { columns, rows, series, truncated: false, elapsedMs: 84 };
  };
  const flat = (r) => { const sv = servers.find((x) => x.id === r.serverId) || srv({}); return { ...r, group: sv.group, color: sv.color, production: sv.production, ssh: sv.ssh, share: sv.share, appPath: r.appPath || sv.appPath }; };
  const cbs = {};
  let n = 1;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
  // Which window this page plays (`?win=main-2`: a window opened with ⌘⇧N), as Tauri's metadata says.
  const qs = new URLSearchParams(location.search);
  const winLabel = qs.get("win") || "main";
  // Another window: its id (`&wid=`) and whether reopened at startup (`&restored`), as windows.rs sets them.
  if (winLabel !== "main") window.__SKIPPER_WINDOW__ = { id: qs.get("wid") || "w-" + winLabel, restored: qs.has("restored") };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: winLabel }, currentWebview: { windowLabel: winLabel, label: winLabel } },
    transformCallback: (fn) => { const id = n++; cbs[id] = fn; window.__cbs = cbs; return id; },
    unregisterCallback: () => {},
    invoke: async (cmd, a) => {
      window.__calls = (window.__calls || []).concat([[cmd, a]]);
      switch (cmd) {
        case "list_servers": return servers.map((x) => ({ ...x }));
        case "tunnel_list": return window.__tunnelsOn || [];
        case "tunnel_start": {
          const sv = servers.find((x) => x.id === a.serverId); const t = sv.tunnels.find((x) => x.id === a.tunnelId);
          if (t.remoteHost === "10.0.0.250") throw { kind: "other", message: `il server SSH non riesce a raggiungere ${t.remoteHost}:${t.remotePort}` };
          const on = { serverId: sv.id, serverName: sv.name, tunnelId: t.id, label: t.label, remoteHost: t.remoteHost, remotePort: t.remotePort, localPort: t.localPort, kind: t.kind, startedAt: Math.floor(Date.now() / 1000), connections: 1, total: 3, sent: 4200, received: 182000, lastUsed: 0, lastError: null };
          window.__tunnelsOn = (window.__tunnelsOn || []).filter((x) => !(x.serverId === sv.id && x.tunnelId === t.id)).concat([on]);
          (window.__ev?.["tunnels:changed"] || []).forEach((h) => window.__cbs[h]?.({ event: "tunnels:changed", payload: null }));
          return on;
        }
        case "tunnel_stop": case "tunnel_stop_all":
          window.__tunnelsOn = (window.__tunnelsOn || []).filter((x) => a.tunnelId ? !(x.serverId === a.serverId && x.tunnelId === a.tunnelId) : a.serverId ? x.serverId !== a.serverId : false);
          (window.__ev?.["tunnels:changed"] || []).forEach((h) => window.__cbs[h]?.({ event: "tunnels:changed", payload: null }));
          return null;
        case "tunnel_free_port": return a.from + 1;
        case "server_tunnels_save": { const sv = servers.find((x) => x.id === a.serverId); sv.tunnels = a.tunnels.map((t) => ({ ...t, id: t.id || "t-" + Math.random().toString(36).slice(2, 8) })); return sv; }
        case "list_connections": return resources.map((r) => flat(r));
        case "save_server": { const sv = { ...a.server, id: a.server.id || "srv-new" }; const i = servers.findIndex((x) => x.id === sv.id); if (i >= 0) servers[i] = sv; else servers.push(sv); return sv; }
        case "test_server": await new Promise((r) => setTimeout(r, 150)); return { serverVersion: "Linux app-demo 6.8.0-45-generic", latencyMs: 38, viaSsh: true };
        case "delete_server": servers.splice(servers.findIndex((x) => x.id === a.id), 1); return null;
        case "server_id_map": return {};
        case "save_connection": { const c = { ...a.config, id: a.config.id || "res-" + Math.random().toString(36).slice(2, 8) }; const i = resources.findIndex((x) => x.id === c.id); if (i >= 0) resources[i] = c; else resources.push(c); return flat(c); }
        case "delete_connection": resources.splice(resources.findIndex((x) => x.id === a.id), 1); return null;
        case "test_connection": await new Promise((r) => setTimeout(r, 200)); if (a.config.port === 9999) throw { kind: "other", message: "connessione rifiutata da 127.0.0.1:9999\n(verifica host e porta)" }; return { serverVersion: "MySQL 8.4.3", latencyMs: 42, viaSsh: true };
        case "list_open": return ["r1", "m1"].concat(window.__opened || []).filter((id) => !(window.__closed || []).includes(id));
        case "close_connection": window.__closed = (window.__closed || []).concat([a.id]); window.__opened = (window.__opened || []).filter((x) => x !== a.id); return null;
        case "open_connection": window.__opened = (window.__opened || []).concat([a.id]); return { serverVersion: a.id === "i1" ? "InfluxDB 2.7.10" : a.id === "v1" ? "VNC (RFB 3.8)" : a.id === "w1" ? "Desktop remoto (RDP con NLA)" : "8.4.3" };
        case "has_secrets": return [true, false];
        case "desktop_address": return "127.0.0.1:53389";
        case "desktop_ws_url": if (window.__vncUrl) return window.__vncUrl; throw { kind: "other", message: "nessun ponte VNC nel mock" };
        case "desktop_vnc_password": return "vncpw";
        case "desktop_open_rdp": window.__rdpOpened = a.id; return "127.0.0.1:53389";
        case "desktop_copy_password": return true;
        case "desktop_cursor": {
          // A 16×16 pointer (red square, hotspot 2,3) as the bridge reads it from the PC, then nothing new.
          if (a.after > 0) return new Promise(() => {});
          const px = new Uint8Array(16 * 16 * 4).map((_, i) => (i % 4 === 0 || i % 4 === 3 ? 255 : 0));
          return { seq: 1, kind: "bitmap", width: 16, height: 16, hotX: 2, hotY: 3, rgba: btoa(String.fromCharCode(...px)) };
        }
        case "desktop_rdp_session": if (window.__rdp) return window.__rdp; throw { kind: "other", message: "nessun ponte RDP nel mock" };
        case "list_schemas": return { schemas: ["app", "altro"], current: "app" };
        case "list_objects": return [{ name: "jobs", kind: "table", rowEstimate: "1200", sizeBytes: "65536", comment: null }, { name: "failed_jobs", kind: "table", rowEstimate: "3", sizeBytes: null, comment: null }, { name: "migrations", kind: "table", rowEstimate: "48", sizeBytes: null, comment: null }, { name: "v_stats", kind: "view", rowEstimate: null, sizeBytes: null, comment: null }];
        case "describe_table": {
          const col = (name, dataType, extra = {}) => ({ name, dataType, nullable: true, default: null, primaryKey: false, autoIncrement: false, generated: false, comment: null, ...extra });
          return { columns: [col("id", "bigint unsigned", { nullable: false, primaryKey: true, autoIncrement: true }), col("queue", "varchar(255)", { nullable: false, comment: "nome della coda" }), col("job", "varchar(120)"), col("attempts", "tinyint unsigned", { nullable: false, default: "0" }), col("reserved_at", "int unsigned"), col("available_at", "int unsigned", { nullable: false }), col("created_at", "int unsigned", { nullable: false })],
            indexes: { columns: [{ name: "index", typeName: "" }, { name: "columns", typeName: "" }, { name: "unique", typeName: "" }, { name: "type", typeName: "" }], rows: [["PRIMARY", "id", "UNIQUE", "BTREE"], ["jobs_queue_index", "queue", "", "BTREE"]], rowsAffected: 0, truncated: false },
            foreignKeys: { columns: [], rows: [], rowsAffected: 0, truncated: false } };
        }
        case "browse_table": {
          const jobs = ["App\\Jobs\\SyncOrders", "App\\Jobs\\SendInvoice", "App\\Jobs\\ImportTelemetry", "App\\Jobs\\RecalcStock"];
          const queues = ["default", "mqtt", "default", "reports"];
          const rows = Array.from({ length: 40 }, (_, i) => [String(1201 - i), queues[i % 4], jobs[i % 4], String(i % 3), i % 5 === 0 ? String(1762430000 + i) : null, String(1762430000 + i * 7), String(1762429000 + i * 7)]);
          const where = a.options.filter ? " WHERE " + a.options.filter : "";
          return { sql: "SELECT * FROM `jobs`" + where + " ORDER BY `id` DESC LIMIT 200", result: { columns: ["id", "queue", "job", "attempts", "reserved_at", "available_at", "created_at"].map((name) => ({ name, typeName: name === "queue" || name === "job" ? "VARCHAR" : "BIGINT" })), rows: a.options.filter && a.options.filter.includes("mqtt") ? rows.filter((r) => r[1] === "mqtt") : rows, rowsAffected: 0, truncated: false } };
        }
        case "run_query": if (/selec /i.test(a.sql)) return { elapsedMs: 2, error: "You have an error in your SQL syntax; check the manual that corresponds to your MySQL server version for the right syntax to use near 'selec queue from jobs' at line 1", results: [] };
          if (/^EXPLAIN FORMAT=JSON/i.test(a.sql)) return { elapsedMs: 3, error: null, results: [{ columns: [{ name: "EXPLAIN", typeName: "JSON" }], rows: [["{\n  \"query_block\": {\n    \"select_id\": 1,\n    \"cost_info\": {\n      \"query_cost\": \"2.20\"\n    },\n    \"ordering_operation\": {\n      \"using_filesort\": true,\n      \"grouping_operation\": {\n        \"using_temporary_table\": true,\n        \"using_filesort\": false,\n        \"nested_loop\": [\n          {\n            \"table\": {\n              \"table_name\": \"j\",\n              \"access_type\": \"ALL\",\n              \"rows_examined_per_scan\": 1,\n              \"rows_produced_per_join\": 1,\n              \"filtered\": \"100.00\",\n              \"cost_info\": {\n                \"read_cost\": \"1.00\",\n                \"eval_cost\": \"0.10\",\n                \"prefix_cost\": \"1.10\",\n                \"data_read_per_join\": \"1K\"\n              },\n              \"used_columns\": [\n                \"id\",\n                \"queue\",\n                \"attempts\"\n              ],\n              \"attached_condition\": \"(`app`.`j`.`attempts` > 0)\"\n            }\n          },\n          {\n            \"table\": {\n              \"table_name\": \"f\",\n              \"access_type\": \"ALL\",\n              \"rows_examined_per_scan\": 1,\n              \"rows_produced_per_join\": 1,\n              \"filtered\": \"100.00\",\n              \"using_join_buffer\": \"hash join\",\n              \"cost_info\": {\n                \"read_cost\": \"1.00\",\n                \"eval_cost\": \"0.10\",\n                \"prefix_cost\": \"2.20\",\n                \"data_read_per_join\": \"1K\"\n              },\n              \"used_columns\": [\n                \"id\",\n                \"queue\"\n              ],\n              \"attached_condition\": \"<if>(is_not_null_compl(f), (`app`.`f`.`queue` = `app`.`j`.`queue`), true)\"\n            }\n          }\n        ]\n      }\n    }\n  }\n}".replace(/"rows_examined_per_scan": 1,/, '"rows_examined_per_scan": 48210,')]], rowsAffected: 0, truncated: false }] };
          if (/giorno/i.test(a.sql)) return { elapsedMs: 12, error: null, results: [{ columns: [{ name: "giorno", typeName: "DATE" }, { name: "creati", typeName: "BIGINT" }, { name: "falliti", typeName: "BIGINT" }], rows: Array.from({ length: 30 }, (_, i) => [new Date(Date.UTC(2026, 9, 10 + i)).toISOString().slice(0, 10), String(Math.round(1200 + 500 * Math.sin(i / 4))), String(Math.round(40 + 30 * Math.abs(Math.cos(i / 3))))]), rowsAffected: 0, truncated: false }] };
          if (a.id === "o1") return { elapsedMs: 9, error: null, pending: /^\s*(update|insert|delete)/i.test(a.sql) && !window.__autocommit ? true : false, results: [{ columns: [], rows: [], rowsAffected: 1, truncated: false }] }; return { elapsedMs: 18, error: null, results: [{ columns: [{ name: "queue", typeName: "VARCHAR" }, { name: "in_coda", typeName: "BIGINT" }, { name: "piu_vecchio", typeName: "DATETIME" }], rows: [["default", "412", "2026-11-06 09:12:44"], ["mqtt", "37", "2026-11-06 13:20:02"], ["reports", "5", "2026-11-06 13:31:10"]], rowsAffected: 0, truncated: false }] };
        case "list_processes": return { columns: [{ name: "Id", typeName: "" }, { name: "User", typeName: "" }, { name: "db", typeName: "" }, { name: "Time", typeName: "" }, { name: "Info", typeName: "" }], rows: [["812", "app", "app", "0", "SELECT * FROM jobs"]], rowsAffected: 0, truncated: false };
        case "search_structure": return { truncated: false, warnings: [], matches: [
          { kind: "table", object: "jobs", objectKind: "table", name: null, detail: null, field: "nome", snippet: null },
          { kind: "column", object: "failed_jobs", objectKind: "table", name: "job_uuid", detail: "varchar(255)", field: "nome", snippet: null },
          { kind: "column", object: "orders", objectKind: "table", name: "status", detail: "tinyint", field: "commento", snippet: "stato del job di spedizione: 0 = in coda" },
          { kind: "index", object: "jobs", objectKind: "table", name: "jobs_queue_index", detail: "queue", field: "nome", snippet: null },
          { kind: "foreignKey", object: "job_logs", objectKind: "table", name: "fk_logs_job", detail: "job_id → jobs(id)", field: "dettaglio", snippet: null },
          { kind: "procedure", object: "purge_old", objectKind: "procedure", name: null, detail: null, field: "definizione", snippet: "BEGIN DELETE FROM jobs WHERE created_at < NOW() - INTERVAL 30 DAY; DELETE FROM failed_jobs WHERE …" },
        ] };
        case "redis_databases": return { count: 16, keyspace: [[0, 48], [2, 5]] };
        case "redis_scan": return { cursor: "120", keys };
        case "redis_search_in_key": {
          const d = details[a.key.text]; const nd = a.caseSensitive ? a.needle : a.needle.toLowerCase();
          const has = (t) => (a.caseSensitive ? t : t.toLowerCase()).includes(nd);
          let m = [];
          if (d.type === "hash") m = d.entries.filter(([f, v]) => has(f.text) || has(v.text)).map(([f, v]) => ({ el: f, value: v, extra: null }));
          if (d.type === "list") m = d.items.map((x, i) => [x, i]).filter(([x]) => has(x.text)).map(([x, i]) => ({ el: x, value: x, extra: String(i) }));
          return { kind: d.type, matches: m, scanned: 3, complete: true };
        }
        case "redis_get": {
          const k = a.key.text;
          const value = details[k] ?? { type: "string", value: k.startsWith("bin") ? { text: "\\x80x", hex: "8078" } : s("plain value") };
          const e = keys.find((x) => x.key.text === k);
          const len = value.type === "string" ? value.value.text.length : 5;
          return { key: a.key, kind: e?.kind ?? "string", ttlMs: e?.ttlMs ?? -1, length: len, memory: 1234, encoding: "listpack", value, truncated: false };
        }
        case "redis_info": { window.__n = (window.__n || 0) + 1; const k = window.__n; return info.replace("instantaneous_ops_per_sec:230", "instantaneous_ops_per_sec:" + Math.round(200 + 80 * Math.sin(k / 2))).replace("keyspace_hits:9000", "keyspace_hits:" + (9000 + k * 90)).replace("keyspace_misses:1000", "keyspace_misses:" + (1000 + k * 12)).replace("connected_clients:14", "connected_clients:" + (12 + (k % 5))); }
        case "redis_console": return { reply: { t: "arr", v: [{ t: "str", v: s("a") }, { t: "int", v: 3 }, { t: "arr", v: [{ t: "nil" }, { t: "status", v: "OK" }] }] }, elapsedMs: 2, select: null };
        case "redis_exec":
          if (a.args[0].text === "SLOWLOG") return { t: "arr", v: [{ t: "arr", v: [{ t: "int", v: 7 }, { t: "int", v: 1730838000 }, { t: "int", v: 15300 }, { t: "arr", v: [{ t: "str", v: s("KEYS") }, { t: "str", v: s("*") }] }, { t: "str", v: s("10.0.0.4:5555") }, { t: "str", v: s("") }] }] };
          if (a.args[0].text === "CLIENT") return { t: "str", v: s("id=3 addr=10.0.0.4:5555 name= age=10 idle=0 db=0 cmd=client|list flags=N tot-mem=20000 lib-name=redis-rs\n") };
          return { t: "status", v: "OK" };
        case "redis_monitor_start": {
          const id = Number(String(a.channel).replace("__CHANNEL__:", "")) || a.channel.id;
          setTimeout(() => cbs[id]?.({ index: 0, message: ['1730838000.123 [0 10.0.0.4:5555] "GET" "laravel:x"', '1730838000.124 [0 10.0.0.4:5555] "HSET" "app:job:1" "a" "b"'] }), 200);
          return null;
        }
        case "plugin:window|is_fullscreen": return !!window.__fullscreen;
        case "plugin:window|set_fullscreen": window.__fullscreen = !!a.value; return null;
        case "plugin:dialog|save": return "/Users/utente/Desktop/out.sql.gz";
        case "plugin:dialog|open": return "/Users/utente/Desktop/in.sql.gz";
        case "dump_start": case "export_start": case "copy_start": case "quick_copy_start": case "restore_start": {
          const id = a.channel.id ?? Number(String(a.channel).replace("__CHANNEL__:", ""));
          const send = (m, i) => cbs[id]?.({ index: i, message: m });
          setTimeout(() => send({ event: "progress", bytes: 52_000_000, rows: 340, total: cmd === "copy_start" ? 1000 : null, elapsedMs: 4200, message: null }, 0), 100);
          if (cmd === "quick_copy_start") setTimeout(() => send({ event: "done", bytes: 0, rows: 1203, elapsedMs: 1800, path: null, warnings: "jobs: colonne assenti nella destinazione, ignorate: extra" }, 1), 200);
          if (cmd === "export_start") setTimeout(() => send({ event: "done", bytes: 1_200_000, rows: 1200, elapsedMs: 900, path: "/Users/utente/Desktop/out.csv", warnings: "" }, 1), 200);
          if (cmd === "restore_start") setTimeout(() => send({ event: "failed", message: "ripristino non riuscito (codice Some(1)):\nERROR 1064 (42000) at line 2: You have an error in your SQL syntax" }, 1), 200);
          window.__lastJob = a;
          return null;
        }
        case "profile_list": return window.__profiles || [];
        case "profile_upsert": {
          const list = window.__profiles || [];
          const pr = { ...a.profile, id: a.profile.id || "p" + (list.length + 1), updatedAt: "2026-11-07 12:00:00" };
          window.__profiles = list.some((x) => x.id === pr.id) ? list.map((x) => (x.id === pr.id ? pr : x)) : [...list, pr];
          return pr;
        }
        case "profile_delete": window.__profiles = (window.__profiles || []).filter((x) => x.id !== a.id); return null;
        case "count_rows": await new Promise((r) => setTimeout(r, 150)); return a.filter ? "300" : "1200";
        case "table_info": {
          window.__lastInfo = a;
          const big = a.table === "failed_jobs";
          return {
            general: { engine: "InnoDB", collation: "utf8mb4_unicode_ci", rowFormat: "Dynamic", comment: big ? null : "Coda dei job Laravel", partitioned: false, created: "2025-03-12 09:14:02", updated: new Date(Date.now() - 3 * 60000).toISOString(), analyzed: "2026-11-06 22:10:00" },
            size: { rowsEstimate: big ? 2400000 : 1180, data: big ? 1.6e9 : 3145728, index: big ? 420e6 : 1048576, toast: null, free: big ? 610e6 : 0, total: big ? 2.02e9 : 4194304, avgRow: big ? 666 : 2666 },
            autoIncrement: { column: "id", dataType: big ? "int" : "bigint unsigned", current: big ? "1503238553" : "1202", max: big ? "2147483647" : "18446744073709551615", pct: big ? 70 : 0 },
            indexes: [
              { name: "PRIMARY", columns: ["id"], unique: true, primary: true, size: 3145728, cardinality: 1180, uses: 5210 },
              { name: "jobs_queue_index", columns: ["queue"], unique: false, primary: false, size: 524288, cardinality: 4, uses: 88213 },
              { name: "jobs_old_reserved", columns: ["reserved_at", "attempts"], unique: false, primary: false, size: 524288, cardinality: 120, uses: 0 },
            ],
            activity: { reads: 1820331, inserts: 40213, updates: 80110, deletes: 39980, fullScanReads: 12044, seqScans: null, idxScans: null, liveRows: null, deadRows: null, lastVacuum: null, lastAutovacuum: null },
            recent: { maxKey: { column: "id", value: "1201", epoch: false, indexed: true }, dates: [{ column: "created_at", value: new Date(Date.now() - 40000).toISOString(), epoch: true, indexed: true }], skipped: big ? ["updated_at"] : [] },
            uptimeSecs: 12 * 86400,
            notes: big ? ["ultima analisi e dimensione degli indici: servono i permessi di lettura su mysql.innodb_*_stats"] : [],
          };
        }
        case "table_daily_counts": return Array.from({ length: 30 }, (_, i) => { const d = new Date(Date.now() - (29 - i) * 86400000); return [d.toISOString().slice(0, 10), Math.round(1200 + 600 * Math.sin(i / 3) + (i % 7 === 0 ? -900 : 0))]; });
        case "preview_edits": return a.edits.map((e) => e.op === "delete" ? "DELETE FROM `" + a.table + "` WHERE " + Object.entries(e.key).map(([k, v]) => "`" + k + "` = '" + v + "'").join(" AND ") : e.op.toUpperCase() + " …");
        case "apply_edits": return { applied: a.edits.length, rowsAffected: a.edits.map(() => 1) };
        case "data_diff": {
          window.__lastDiff = a;
          const id = a.channel.id ?? Number(String(a.channel).replace("__CHANNEL__:", ""));
          cbs[id]?.({ index: 0, message: { event: "progress", bytes: 0, rows: 1500, total: 2400, elapsedMs: 300, message: "confronto con jobs (B)" } });
          await new Promise((r) => setTimeout(r, 300));
          return { keyColumns: ["id"], columns: ["queue", "job", "attempts", "reserved_at", "available_at", "created_at"], onlyAColumns: [], onlyBColumns: ["note"], rowsA: 1200, rowsB: 1196, identical: 1185, different: 3, onlyA: 12, onlyB: 8, truncated: false,
            rows: [
              { kind: "different", key: ["1201"], changed: ["attempts", "reserved_at"], a: ["0", "1762430000"], b: ["2", null], },
              { kind: "different", key: ["1188"], changed: ["queue"], a: ["mqtt"], b: ["default"] },
              { kind: "different", key: ["1150"], changed: ["job"], a: ["App\\Jobs\\SyncOrders"], b: ["App\\Jobs\\SyncOrdersV2"] },
              ...Array.from({ length: 12 }, (_, i) => ({ kind: "onlyA", key: [String(1190 + i)], changed: [], a: [], b: [] })),
              ...Array.from({ length: 8 }, (_, i) => ({ kind: "onlyB", key: [String(1300 + i)], changed: [], a: [], b: [] })),
            ] };
        }
        case "server_overview": return { hostname: "app-demo", os: "Ubuntu 24.04.1 LTS", uptimeSecs: 954321, load: [1.2, 0.9, 0.7], cpus: 4, memTotal: 8e9, memAvailable: 1.1e9, swapTotal: 2e9, swapFree: 1.5e9,
          disks: [{ filesystem: "/dev/sda1", mount: "/", size: 1e11, used: 8.7e10, available: 1.3e10, percent: 87 }, { filesystem: "/dev/sdb1", mount: "/var/lib/mysql", size: 5e10, used: 1e10, available: 4e10, percent: 20 }],
          services: [
            { unit: "app-mqtt.service", description: "App MQTT", active: "failed", sub: "failed", relevant: true, restarts: 7, since: null, pid: null, memory: null, enabled: "enabled", canReload: false, needReload: window.__unitsReloaded ? false : true },
            { unit: "mysql.service", description: "MySQL Community Server", active: window.__mysqlState ?? "active", sub: window.__mysqlState === "inactive" ? "dead" : "running", relevant: true, restarts: 0, since: "Mon 2026-11-02 10:00:00 CET", pid: 812, memory: 734003200, enabled: "enabled", canReload: false, needReload: false },
            { unit: "app-queue@default.service", description: "App queue worker", active: "active", sub: "running", relevant: true, restarts: 2, since: "Wed 2026-11-04 08:00:00 CET", pid: 1500, memory: 90000000, enabled: "enabled", canReload: true, needReload: false },
            { unit: "ssh.service", description: "OpenBSD Secure Shell server", active: "active", sub: "running", relevant: false, restarts: 0, since: null, pid: 700, memory: 5000000, enabled: "enabled", canReload: true, needReload: false }],
          certs: [{ domain: "api.cliente.it", notAfter: "2026-11-25T08:00:00+00:00", daysLeft: 17 }, { domain: "app.cliente.it", notAfter: "2027-01-30T08:00:00+00:00", daysLeft: 83 }], systemd: true,
          docker: { total: 5, running: 4, unhealthy: 1, restarting: 0, exited: 1, problems: ["shop-worker-1 unhealthy"], error: null } };
        case "docker_detected": return { srvA: { installed: true, version: "27.3.1", at: Math.floor(Date.now() / 1000) } };
        case "docker_probe": return a.id === "srvA" ? { installed: true, version: "27.3.1", compose: "2.29.7", error: null } : { installed: false, version: null, compose: null, error: null };
        case "docker_overview": {
          const st = (window.__dockerState ??= {});
          const c = (id, name, project, service, image, state, extra = {}) => ({ id: id.repeat(32), name, project, service, image, state: st[name] ?? state, status: (st[name] ?? state) === "running" ? `Up 3 hours${extra.health ? ` (${extra.health})` : ""}` : "Exited (0) 2 days ago", health: null, ports: "", networks: `${project ?? "bridge"}_default`, created: "2026-11-01 10:00:00 +0100 CET", restartCount: 0, restartPolicy: "unless-stopped", exitCode: 0, oomKilled: false, startedAt: new Date(Date.now() - 3 * 3600e3).toISOString(), ...extra });
          return { error: null,
            containers: [
              c("a1", "shop-web-1", "shop", "web", "nginx:1.27", "running", { health: "healthy", ports: "0.0.0.0:8080->80/tcp, :::8080->80/tcp" }),
              c("b2", "shop-worker-1", "shop", "worker", "registry.cliente.it/shop/worker:2.4.1", "running", { health: "unhealthy", restartCount: 4 }),
              c("c3", "shop-redis-1", "shop", "redis", "redis:7-alpine", "running", { ports: "127.0.0.1:6380->6379/tcp" }),
              c("e5", "metabase-metabase-1", "metabase", "metabase", "metabase/metabase:v0.50", "exited"),
              c("d4", "portainer", null, null, "portainer/portainer-ce:2.21", "running", { ports: "127.0.0.1:9443->9443/tcp", restartPolicy: "always" }),
            ],
            df: [{ kind: "Images", total: "9", active: "5", size: "4.2GB", reclaimable: "1.1GB (26%)" }, { kind: "Containers", total: "5", active: "4", size: "120MB", reclaimable: "8MB (6%)" }, { kind: "Local Volumes", total: "4", active: "3", size: "2.3GB", reclaimable: "0B (0%)" }, { kind: "Build Cache", total: "0", active: "0", size: "0B", reclaimable: "0B" }] };
        }
        case "docker_inspect": return { Id: a.container, Name: "/shop-web-1", Created: "2026-11-01T09:00:00Z", State: { Status: "running", StartedAt: "2026-11-10T07:00:00Z", FinishedAt: "0001-01-01T00:00:00Z", ExitCode: 0, OOMKilled: false, Error: "" },
          Config: { Image: "nginx:1.27", Cmd: ["nginx", "-g", "daemon off;"], Entrypoint: ["/docker-entrypoint.sh"], WorkingDir: "", User: "", Env: ["APP_ENV=production", "DB_PASSWORD=finto-segreto", "PATH=/usr/local/sbin:/usr/local/bin"], Labels: { "com.docker.compose.project": "shop", "com.docker.compose.service": "web" } },
          HostConfig: { RestartPolicy: { Name: "unless-stopped", MaximumRetryCount: 0 } },
          Mounts: [{ Type: "volume", Name: "shop_static", Source: "/var/lib/docker/volumes/shop_static/_data", Destination: "/usr/share/nginx/html", RW: true }, { Type: "bind", Source: "/srv/shop/nginx.conf", Destination: "/etc/nginx/nginx.conf", RW: false }],
          NetworkSettings: { Networks: { shop_default: { IPAddress: "172.18.0.3" } }, Ports: { "80/tcp": [{ HostIp: "0.0.0.0", HostPort: "8080" }] } } };
        case "docker_resources": {
          const gone = (window.__dockerGone ??= {});
          return { error: null,
            images: [
              { id: "sha256:" + "11".repeat(32), repository: "nginx", tag: "1.27", size: "192MB", created: "3 settimane fa", dangling: false, usedBy: ["shop-web-1"] },
              { id: "sha256:" + "22".repeat(32), repository: "registry.cliente.it/shop/worker", tag: "2.4.1", size: "480MB", created: "2 giorni fa", dangling: false, usedBy: ["shop-worker-1"] },
              { id: "sha256:" + "66".repeat(32), repository: "registry.cliente.it/shop/worker", tag: "2.4.0", size: "478MB", created: "2 settimane fa", dangling: false, usedBy: [] },
              { id: "sha256:" + "55".repeat(32), repository: "<none>", tag: "<none>", size: "470MB", created: "1 mese fa", dangling: true, usedBy: [] },
            ].filter((i) => !gone[i.id]),
            volumes: [
              { name: "shop_mysql", driver: "local", mountpoint: "/var/lib/docker/volumes/shop_mysql/_data", project: "shop", anonymous: false, usedBy: ["shop-db-1"] },
              { name: "portainer_data", driver: "local", mountpoint: "/var/lib/docker/volumes/portainer_data/_data", project: null, anonymous: false, usedBy: ["portainer"] },
              { name: "9f2c".repeat(16), driver: "local", mountpoint: "/var/lib/docker/volumes/9f2c…/_data", project: null, anonymous: true, usedBy: [] },
            ].filter((v) => !gone[v.name]),
            networks: [
              { id: "n1", name: "shop_default", driver: "bridge", scope: "local", internal: false, builtin: false, usedBy: ["shop-web-1", "shop-worker-1", "shop-redis-1"] },
              { id: "n2", name: "vecchia_rete", driver: "bridge", scope: "local", internal: false, builtin: false, usedBy: [] },
              { id: "n3", name: "bridge", driver: "bridge", scope: "local", internal: false, builtin: true, usedBy: ["portainer"] },
            ].filter((n) => !gone[n.name]),
            df: [{ kind: "Images", total: "4", active: "2", size: "1.6GB", reclaimable: "948MB (58%)" }, { kind: "Containers", total: "5", active: "4", size: "120MB", reclaimable: "8MB (6%)" }, { kind: "Local Volumes", total: "3", active: "2", size: "2.3GB", reclaimable: "12MB (0%)" }, { kind: "Build Cache", total: "0", active: "0", size: "0B", reclaimable: "0B" }] };
        }
        case "docker_volume_sizes": return { shop_mysql: "2.1GB", portainer_data: "312kB", ["9f2c".repeat(16)]: "12MB" };
        case "docker_remove": { const gone = (window.__dockerGone ??= {}); for (const n of a.names) gone[n] = true; return ""; }
        case "docker_prune": return a.what === "builder" ? "0B" : "470MB";
        case "docker_action": {
          const st = (window.__dockerState ??= {});
          for (const n of a.names) st[n] = ["stop", "kill"].includes(a.action) ? "exited" : "running";
          return "";
        }
        case "app_lock_state": return { locked: !!window.__locked, enabled: true, available: true };
        case "app_unlock":
          if (window.__unlockFail) { window.__unlockFail--; throw { kind: "other", message: "conferma con Touch ID non riuscita: annullata" }; }
          window.__locked = false; return { locked: false, enabled: true, available: true };
        case "app_lock_set": return { locked: false, enabled: a.on, available: true };
        case "sudo_saved": return !!window.__sudoSaved;
        case "sudo_forget": window.__sudoSaved = false; return null;
        case "service_action": {
          // The first root action wants the sudo password (devpw), then it is «remembered».
          if (!window.__sudoOk && a.password !== "devpw") throw { kind: "sudoPassword", message: a.password ? "password sudo errata" : "serve la password sudo", wrong: !!a.password };
          window.__sudoOk = true;
          if (a.remember) window.__sudoSaved = true;
          if (a.unit === "mysql.service") window.__mysqlState = a.action === "stop" ? "inactive" : "active";
          return { active: a.action === "stop" ? "inactive" : "active", sub: a.action === "stop" ? "dead" : "running", enabled: a.action === "disable" ? "disabled" : "enabled" };
        }
        case "service_unit_file": return a.unit === "mysql.service"
          ? { unit: a.unit, path: "/lib/systemd/system/mysql.service", packaged: true, content: "[Unit]\nDescription=MySQL Community Server\nAfter=network.target\n\n[Service]\nType=notify\nUser=mysql\nExecStart=/usr/sbin/mysqld\nLimitNOFILE=10000\n\n[Install]\nWantedBy=multi-user.target\n", dropins: [], overridePath: "/etc/systemd/system/mysql.service.d/override.conf", enabled: "enabled", canReload: false, needReload: false }
          : { unit: a.unit, path: `/etc/systemd/system/${a.unit}`, packaged: false, content: "[Unit]\nDescription=App MQTT\n\n[Service]\nUser=deploy\nWorkingDirectory=/var/www/app\nExecStart=/usr/bin/php artisan app:mqtt\nRestart=always\n\n[Install]\nWantedBy=multi-user.target\n", dropins: [], overridePath: `/etc/systemd/system/${a.unit}.d/override.conf`, enabled: "enabled", canReload: false, needReload: true };
        case "service_unit_save": window.__unitsReloaded = true; return { path: a.path, backup: null, warnings: "", state: { active: "active", sub: "running", enabled: "enabled" } };
        case "systemd_reload": window.__unitsReloaded = true; return null;
        case "logs_start": {
          const id = a.channel.id;
          setTimeout(() => cbs[id]?.({ index: 0, message: ["2026-11-05T10:00:01+0100 host app-mqtt[100]: avvio", "2026-11-05T10:00:02+0100 host app-mqtt[100]: ERROR connection refused emqx:1883", "2026-11-05T10:00:03+0100 host systemd[1]: app-mqtt.service: Failed with result 'exit-code'."] }), 100);
          return null;
        }
        case "queue_summary": return { failedTotal: 3, failed24h: 2,
          queues: { columns: [], rows: [["default", "12", "1", "1730800000", "1"], ["mqtt", "0", "0", null, null]], rowsAffected: 0, truncated: false },
          failedByClass: { columns: [], rows: [["App\\Jobs\\SyncOrders", "2", "2026-11-05 09:00:00"], ["App\\Jobs\\Mqtt", "1", "2026-11-04 10:00:00"]], rowsAffected: 0, truncated: false } };
        case "failed_jobs": return { total: 3, jobs: [
          { id: "3", uuid: "u3", connection: "redis", queue: "mqtt", job: "App\\Jobs\\Mqtt", failedAt: "2026-11-04 10:00:00", exceptionHead: "Error: broker unreachable", exception: "Error: broker unreachable\n#0 ...", payload: '{"displayName":"App\\\\Jobs\\\\Mqtt"}', retryable: false },
          { id: "2", uuid: "u2", connection: "database", queue: "default", job: "App\\Jobs\\SyncOrders", failedAt: "2026-11-05 09:00:00", exceptionHead: "Exception: timeout after 60s", exception: "Exception: timeout after 60s\n#0 /var/www/app/Jobs/SyncOrders.php(42)", payload: '{"displayName":"App\\\\Jobs\\\\SyncOrders","attempts":3}', retryable: true }] };
        case "dashboard_check": {
          await new Promise((r) => setTimeout(r, 150));
          if (a.id === "r1") return { ok: true, latencyMs: 42, version: "Redis 8", error: null, jobsPending: null, failedTotal: null, failed24h: null, host: null, hostError: null, replica: null };
          if (a.id === "x1") return { ok: false, latencyMs: 15000, version: "", error: "timeout connessione SSH a cliente-b.example:22", jobsPending: null, failedTotal: null, failed24h: null, host: null, hostError: null, replica: null };
          return { ok: true, latencyMs: 88, version: "MySQL 8.4", error: null, jobsPending: 12, failedTotal: 3, failed24h: 2, host: { diskMaxPercent: 87, loadPerCpu: 0.3, memAvailablePercent: 14, failedUnits: ["app-mqtt.service"], cert: { domain: "api.cliente.it", notAfter: "2026-11-25T08:00:00+00:00", daysLeft: 17 } }, hostError: null, replica: null };
        }
        case "plugin:event|listen": { window.__ev = window.__ev || {}; (window.__ev[a.event] = window.__ev[a.event] || []).push(a.handler); return a.handler; }
        case "plugin:event|unlisten": return null;
        case "monitor_status": {
          const m = (window.__mon = window.__mon || { settings: { ids: null, intervalMin: 15, keepInTray: true, notify: true, snooze: {}, maintenance: {}, ntfy: { enabled: false, url: "https://ntfy.example.com", problems: true, recovered: true, disk: true, brave: true, maintenance: false }, netbird: { enabled: true, url: "https://api.netbird.io" } }, entries: {}, running: false, lastRound: null, networkOutage: false });
          const apiChecks = (window.__apiItems || []).filter((i) => i.kind === "request" && i.data.health?.enabled).map((i) => ({ id: i.id, serverId: "srvA", serverName: "demo produzione", group: "demo", production: true, name: i.data.name, method: i.data.method, url: i.data.url }));
          const hosts = [{ id: "srvA", name: "demo produzione", group: "demo", production: true }];
          const watched = [...(m.settings.ids ?? ["m1", "x1"]), "srvA", ...apiChecks.map((c) => c.id)];
          return { ...m, watched, apiChecks, servers: hosts, ntfyToken: !!window.__ntfyTok, netbirdToken: true };
        }
        case "monitor_set_settings": window.__mon.settings = a.settings; return null;
        case "monitor_run_now": {
          const m = window.__mon; const ts = Math.floor(Date.now() / 1000);
          const base = { jobsPending: null, failedTotal: null, failed24h: null, host: null, hostError: null, replica: null, redis: null, errorKind: null };
          const checks = {
            r1: { ...base, ok: true, latencyMs: 42, version: "Redis 8", error: null, level: "ok", notes: [], redis: { usedMemory: 52428800, maxmemory: 0, evictedKeys: 0, connectedClients: 14, rejectedConnections: 0, queuePending: 12 } },
            x1: { ...base, ok: false, latencyMs: 15000, version: "", error: "timeout connessione SSH a cliente-b.example:22", level: "bad", notes: ["timeout connessione SSH a cliente-b.example:22"], errorKind: "network" },
            m1: { ...base, ok: true, latencyMs: 88, version: "MySQL 8.4", error: null, jobsPending: 12, failedTotal: 3, failed24h: 2, level: "warn", notes: ["2 job falliti nelle ultime 24h"] },
            srvA: { ...base, ok: true, latencyMs: 140, version: "Ubuntu 24.04.1 LTS", error: null, host: { diskMaxPercent: 87, loadPerCpu: 0.3, memAvailablePercent: 14, failedUnits: ["app-mqtt.service"], cert: { domain: "api.cliente.it", notAfter: "2026-11-25T08:00:00+00:00", daysLeft: 17 } }, level: "bad", notes: ["servizi in errore: app-mqtt", "disco al 87%", "memoria libera 14%", "certificato HTTPS di api.cliente.it scade fra 17 giorni"] },
            r5: { ...base, ok: true, latencyMs: 2840, version: "HTTP 200", error: null, level: "warn", notes: ["lenta: 2840 ms (massimo 1500 ms)"] },
            o1: { ...base, ok: false, latencyMs: 30, version: "", error: "Host key sconosciuta per oracle.example:22 (SHA256:abc)", level: "bad", notes: ["Host key sconosciuta per oracle.example:22 (SHA256:abc)"], errorKind: "config" },
          };
          for (const id of [...(a.ids ?? ["m1", "x1"]), "srvA"]) m.entries[id] = { check: checks[id] ?? { ...base, ok: true, latencyMs: 20, version: "", error: null, level: "ok", notes: [] }, at: ts, confirmed: id === "x1" ? "ok" : (id === "srvA" ? "bad" : id === "m1" ? "warn" : null), diskFullDays: id === "srvA" ? 5.2 : null, netbird: null };
          m.lastRound = ts;
          setTimeout(() => (window.__ev?.["monitor:update"] || []).forEach((h) => cbs[h]?.({ event: "monitor:update", id: 1, payload: null })), 50);
          return null;
        }
        case "server_timeline": {
          const t = (min) => new Date(Date.now() - min * 60000).toISOString();
          return { notes: [], events: [
            { at: t(5), kind: "health", title: "Monitoraggio: host tornato a posto", detail: "", level: "ok", resource: null },
            { at: t(32), kind: "change", title: "SQL", detail: "UPDATE settings SET value = '0' WHERE name = 'maintenance'", level: null, resource: "Demo MySQL" },
            { at: t(40), kind: "brave", title: "Brave", detail: "sudo senza password revocato (Revoca ora)", level: null, resource: null },
            { at: t(44), kind: "brave", title: "Brave claude: comando", detail: "sudo systemctl restart app-mqtt\nMotivo dell'agente: il servizio è in errore da stanotte\nexit 0 in 812 ms", level: null, resource: null },
            { at: t(55), kind: "investigation", title: "Indagine «Ordini fermi»", detail: "Agente: il worker MQTT non si collega a EMQX dopo il riavvio delle 03:00", level: null, resource: null },
            { at: t(70), kind: "health", title: "Monitoraggio: host problemi", detail: "", level: "bad", resource: null },
            { at: t(180), kind: "deploy", title: "Commit 3f2a9c1: Aggiorna la sincronizzazione degli ordini", detail: "Mario Rossi · /var/www/app", level: null, resource: null },
            { at: t(600), kind: "maintenance", title: "Manutenzione", detail: "terminata", level: null, resource: null },
            { at: t(1500), kind: "agent", title: "Agente opencode: propose_sql", detail: "UPDATE orders SET status = 'sent' WHERE id = 4211", level: null, resource: "Demo MySQL" },
          ] };
        }
        case "logs_errors": return { dir: "/var/www/app/storage/logs", files: [{ name: "laravel-2026-11-09.log", size: 18400000 }], truncated: false, groups: [
          { level: "ERROR", class: "Illuminate\\Database\\QueryException", message: "SQLSTATE[HY000] [N] Connection refused (SQL: select * from '…' where '…' = N)", count: 128, first: "2026-11-09 03:00:12", last: "2026-11-09 09:41:55", sample: "SQLSTATE[HY000] [2002] Connection refused (SQL: select * from `jobs` where `id` = 4211)", at: "/var/www/app/vendor/laravel/framework/src/Illuminate/Database/Connection.php:801" },
          { level: "ERROR", class: "App\\Exceptions\\MqttUnavailable", message: "Broker MQTT non raggiungibile: emqx:N", count: 37, first: "2026-11-09 03:00:15", last: "2026-11-09 08:12:02", sample: "Broker MQTT non raggiungibile: emqx:1883", at: "/var/www/app/app/Services/Mqtt.php:58" },
          { level: "WARNING", class: null, message: "Ordine '…' senza cliente", count: 4, first: "2026-11-09 07:02:00", last: "2026-11-09 09:00:00", sample: "Ordine 'A-123' senza cliente", at: null },
        ] };
        case "logs_find": await new Promise((r) => setTimeout(r, 120)); return a.pattern ? "./laravel-2026-11-09.log: [2026-11-09 09:41:55] production.ERROR: SQLSTATE[HY000] [2002] Connection refused (SQL: select * from `jobs` where `id` = 4211)\n./laravel-2026-11-09.log: [2026-11-09 09:30:02] production.INFO: Job " + a.pattern + " ripreso\n" : "== ./laravel-2026-11-09.log\n[2026-11-09 09:41:55] production.ERROR: Connection refused\n";
        case "logs_web_stats": return { source: "caddy", dir: "/var/log/caddy", files: [{ name: "app.log", size: 52000000 }], hosts: [["app.cliente.it", 4800], ["api.cliente.it", 200]], lines: 5000, from: "2026-11-09 08:00:01", to: "2026-11-09 09:59:58", status: [4320, 410, 220, 50], hasTimes: true,
          errors: [{ path: "/api/orders/{id}", count: 820, errors: 41, avgMs: 640, maxMs: 30010 }, { path: "/api/sync", count: 60, errors: 9, avgMs: 2210, maxMs: 9800 }],
          slow: [{ path: "/api/sync", count: 60, errors: 9, avgMs: 2210, maxMs: 9800 }, { path: "/api/orders/{id}", count: 820, errors: 41, avgMs: 640, maxMs: 30010 }, { path: "/dashboard", count: 310, errors: 0, avgMs: 180, maxMs: 1200 }],
          top: [{ path: "/api/orders/{id}", count: 820, errors: 41, avgMs: 640, maxMs: 30010 }, { path: "/dashboard", count: 310, errors: 0, avgMs: 180, maxMs: 1200 }, { path: "/login", count: 120, errors: 0, avgMs: 90, maxMs: 300 }] };
        case "web_page_list": return [{ id: "wp-1", name: "Tasks", url: "https://tasks.example.it/", icon: null }, { id: "wp-2", name: "ntfy", url: "https://ntfy.example.it/", icon: null, startup: true }].concat(window.__pagesAdded || []);
        case "web_page_save": { const pg = { icon: null, ...a.page, id: a.page.id || "wp-" + Math.random().toString(36).slice(2, 8) }; window.__pagesAdded = (window.__pagesAdded || []).filter((x) => x.id !== pg.id).concat([pg]); return pg; }
        case "web_show": case "web_hide": case "web_close": case "web_action": case "web_preload": return null;
        case "web_page_icon": return null;
        case "web_url": return null;
        case "prod_snapshots": return [{ id: 7, connId: "m1", snapshot: { schema: "app", table: "settings", columns: ["id", "name", "value"], pk: ["id"], rows: [["4", "maintenance", "1"]] }, restoredAt: null }];
        case "snapshot_restore_preview": return ["UPDATE `app`.`settings` SET `name` = 'maintenance', `value` = '1' WHERE `id` = '4';"];
        case "snapshot_restore": return { applied: 1, rowsAffected: [1] };
        case "brave_list": return [];
        case "brave_status": return { serverId: a.serverId, active: false };
        case "brave_settings_get": case "brave_settings_set": return a.settings || { touchId: true, defaultMinutes: 60, maxTotalMinutes: 240, maxAutoMinutes: 15, extraDangerous: [], extraRead: [], services: ["/usr/bin/systemctl", "/usr/bin/journalctl"] };
        case "health_levels": {
          const h = Math.floor(Date.now() / 3600000) * 3600; const out = [];
          for (let i = a.days * 24 - 1; i >= 0; i--) { if (i % 97 === 50) continue; const k = (i * 7919) % 101; out.push([h - i * 3600, k < 3 ? 2 : k < 12 ? 1 : 0]); }
          return out;
        }
        case "monitor_set_token": if (a.kind === "ntfy") window.__ntfyTok = !!a.token; return null;
        case "ntfy_test": await new Promise((r) => setTimeout(r, 150)); if (a.topic === "errore") throw { kind: "other", message: "ntfy ha risposto 403 Forbidden: forbidden" }; return null;
        case "netbird_peers": return [{ name: "demo-prod", ip: "100.100.0.4", connected: true, lastSeen: new Date().toISOString(), os: "Linux", version: "0.30.1", loginExpired: false }, { name: "cliente-c", ip: "100.100.12.9", connected: false, lastSeen: new Date(Date.now() - 7200000).toISOString(), os: "Linux", version: "0.29.4", loginExpired: false }];
        case "netbird_peer": {
          const prod = { name: "demo-prod", ip: "100.100.0.4", connected: true, lastSeen: new Date().toISOString(), os: "Linux", version: "0.30.1", loginExpired: false };
          const c = { name: "cliente-c", ip: "100.100.12.9", connected: false, lastSeen: new Date(Date.now() - 7200000).toISOString(), os: "Linux", version: "0.29.4", loginExpired: false };
          const local = a.serverId === "srvC" ? { fqdn: "cliente-c.netbird.cloud", ip: "100.100.12.9", status: "Connecting", since: null, connectionType: "-", latencyMs: null } : { fqdn: "demo-prod.netbird.cloud", ip: "100.100.0.4", status: "Connected", since: null, connectionType: "P2P", latencyMs: 12.3 };
          return { api: a.serverId === "srvC" ? c : prod, apiOn: true, local };
        }
        case "netbird_local": return { found: true, running: true, daemonStatus: "Connected", managementUrl: "https://api.netbird.io:443", managementConnected: true, managementError: "", ip: "100.100.5.5", fqdn: "mac.netbird.cloud", version: "0.31.0", peersTotal: 12, peersConnected: 9, peers: [], error: "", problem: null };
        case "docker_stats_start": {
          const id = a.channel.id; let k = 0;
          const tot = {};
          const t = setInterval(() => {
            if (!cbs[id]) return clearInterval(t);
            const st = window.__dockerState ?? {};
            const run = [["a1", "shop-web-1", 2, 60e6], ["b2", "shop-worker-1", 35, 410e6], ["c3", "shop-redis-1", 1, 25e6], ["d4", "portainer", 0.5, 40e6]].filter(([, n]) => (st[n] ?? "running") === "running");
            const rows = run.map(([x, name, cpu, mem]) => {
              const r = (tot[name] ??= { rx: 0, tx: 0, br: 0, bw: 0 });
              r.rx += 5e4 + 4e4 * Math.abs(Math.sin(k / 5)); r.tx += 2e4 + 1e4 * Math.abs(Math.cos(k / 6)); r.br += 1e4; r.bw += 3e4 * Math.abs(Math.sin(k / 4));
              return { id: x.repeat(6), name, cpu: cpu * (1 + 0.5 * Math.sin(k / 3)), mem: mem * (1 + 0.05 * Math.sin(k / 8)), memLimit: 2 * 1024 ** 3, memPct: 2, netRx: r.rx, netTx: r.tx, blockRead: r.br, blockWrite: r.bw, pids: 4 };
            });
            cbs[id]({ index: k, message: { at: Date.now(), rows } });
            k++;
          }, 300);
          window.__liveTimers = (window.__liveTimers || []).concat([t]);
          return null;
        }
        case "host_system": await new Promise((r) => setTimeout(r, 200)); return {
          os: "Ubuntu 24.04.1 LTS", kernel: "6.8.0-45-generic", kernelNewest: "6.8.0-48-generic", uptimeSecs: 954321, bootTime: "2026-11-01 08:12:40", bootsSource: "last",
          boots: [{ start: "2026-11-01 08:12", end: null, clean: null, kernel: "6.8.0-45-generic" }, { start: "2026-10-14 22:03", end: "2026-11-01 08:10", clean: false, kernel: "6.8.0-45-generic" }, { start: "2026-09-02 07:40", end: "2026-10-14 22:01", clean: true, kernel: "6.8.0-40-generic" }],
          rebootRequired: true, rebootPkgs: ["linux-image-6.8.0-48-generic", "libc6"],
          updates: [["openssl", true], ["libssl3t64", true], ["nginx", true], ["curl", false], ["git", false], ["php8.3-fpm", false], ["php8.3-cli", false]].map(([name, security]) => ({ name, from: "1.2.3-1ubuntu1", to: "1.2.3-1ubuntu1.1", security })),
          aptAgeDays: 0.4, unattended: "enabled", unattendedPeriodic: true, unattendedLog: ["2026-11-12 06:41:02,114 INFO No packages found that can be upgraded unattended and no pending auto-removals"], ntp: true, ntpSynced: true, timezone: "Europe/Rome",
          advisories: [
            { id: "reboot-required", label: "Riavvio necessario", detail: "Alcuni aggiornamenti installati (di solito kernel, libc o systemd) diventano attivi solo dopo un riavvio. Lo chiedono: linux-image-6.8.0-48-generic, libc6. Pianifica il riavvio in un momento tranquillo.", risk: "attenzione", command: "cat /var/run/reboot-required.pkgs" },
            { id: "security", label: "3 aggiornamenti di sicurezza in attesa", detail: "Correzioni di sicurezza già pubblicate ma non installate. Controlla l'elenco e installale (meglio fuori dall'orario di lavoro: alcuni servizi si riavviano).", risk: "attenzione", command: "sudo apt update && sudo apt upgrade" },
            { id: "unclean", label: "1 avvio finito senza spegnimento regolare", detail: "Il server si è fermato di colpo (mancanza di corrente, blocco, riavvio forzato dal fornitore) invece di spegnersi.", risk: "attenzione", command: "journalctl -b -1 -n 80 --no-pager" },
          ],
        };
        case "services_diagnosis": await new Promise((r) => setTimeout(r, 200)); return {
          journal: true, more: 0,
          ooms: [{ when: "2026-11-11 03:12", process: "php", pid: 81234, unit: "app-mqtt.service" }, { when: "2026-11-09 23:50", process: "php-fpm8.3", pid: 70112, unit: "php8.3-fpm.service" }],
          units: [
            { unit: "app-mqtt.service", description: "App MQTT", active: "failed", sub: "failed", result: "start-limit-hit", restarts: 7, since: "Wed 2026-11-11 03:13:02 CET", enabled: "enabled", why: "systemd ha smesso di riavviarlo: troppi tentativi in poco tempo. Capita la causa, «Azzera errore» e poi Avvia.", problem: "failed", ooms: [{ when: "2026-11-11 03:12", process: "php", pid: 81234, unit: "app-mqtt.service" }], triggeredBy: null,
              log: ["2026-11-11T03:12:44+0100 app-demo php[81234]: PHP Fatal error:  Allowed memory size of 536870912 bytes exhausted", "2026-11-11T03:12:45+0100 app-demo systemd[1]: app-mqtt.service: Main process exited, code=killed, status=9/KILL", "2026-11-11T03:13:02+0100 app-demo systemd[1]: app-mqtt.service: Start request repeated too quickly.", "2026-11-11T03:13:02+0100 app-demo systemd[1]: Failed to start app-mqtt.service - App MQTT."] },
            { unit: "backup-db.timer", description: "Backup notturno del database", active: "failed", sub: "failed", result: "resources", restarts: 0, since: "Tue 2026-11-10 02:00:00 CET", enabled: "enabled", why: "Mancano le risorse per partire: un file, una cartella, un socket o un utente.", problem: "failed", ooms: [], log: [], triggeredBy: null },
            { unit: "app-queue@default.service", description: "App queue worker", active: "active", sub: "running", result: "success", restarts: 14, since: "Thu 2026-11-12 09:40:11 CET", enabled: "enabled", why: "Gira ma si è riavviato 14 volte.", problem: "loop", ooms: [], triggeredBy: null, log: ["2026-11-12T09:40:10+0100 app-demo php[9921]: Illuminate\\Database\\QueryException: SQLSTATE[HY000] [2002] Connection refused"] },
          ],
          advisories: [
            { id: "failed", label: "2 unità in errore", detail: "Ogni scheda qui sotto dice perché si è fermata e le ultime righe del log. Riavviare senza capire la causa di solito la fa ricadere.", risk: "attenzione", command: null },
            { id: "oom", label: "2 processi uccisi per memoria esaurita negli ultimi 7 giorni", detail: "Il kernel ha finito la RAM e ha ucciso il processo più grande: app-mqtt.service (1), php8.3-fpm.service (1). Guarda «CPU e memoria» per capire chi la consuma.", risk: "attenzione", command: null },
          ],
        };
        case "procs_start": {
          const id = a.channel.id; let k = 0; const mac = a.id === "local"; const G = 1024 ** 3; const M = 1024 ** 2;
          const P = (pid, user, cpu, rss, group, command, extra = {}) => ({ pid, ppid: 1, user, state: "S", cpu, rss, swap: 0, ageSecs: 86400 * 3, cpuSecs: 600, threads: 1, command, group, ...extra });
          const frame = () => {
            const w = Math.abs(Math.sin(k / 3));
            const procs = mac
              ? [P(501, "me", 38 + 20 * w, 1.6 * G, "app:Google Chrome", "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Helper (Renderer).app/Contents/MacOS/Google Chrome Helper (Renderer) --type=renderer"), P(502, "me", 4, 1.1 * G, "app:Google Chrome", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"), P(610, "me", 12, 900 * M, "app:Skipper", "/Applications/Skipper.app/Contents/MacOS/skipper"), P(700, "me", 2, 2.4 * G, "app:Docker", "/Applications/Docker.app/Contents/MacOS/com.docker.backend"), P(0, "root", 3, 0, "kernel", "kernel_task")]
              : [
                  P(812, "mysql", 22 + 10 * w, 2.9 * G, "service:mysql.service", "/usr/sbin/mysqld", { threads: 48, swap: 120 * M }),
                  P(901, "www-data", 99, 180 * M, "service:app-queue.service", "php /var/www/app/artisan queue:work --queue=sync", { ageSecs: 5 * 3600, cpuSecs: 4.6 * 3600 }),
                  ...[1, 2, 3, 4, 5, 6].map((i) => P(950 + i, "www-data", 2 + i * w, 140 * M, "service:php8.3-fpm.service", "php-fpm: pool www", { ppid: 950 })),
                  P(950, "root", 0, 40 * M, "service:php8.3-fpm.service", "php-fpm: master process (/etc/php/8.3/fpm/php-fpm.conf)"),
                  P(1100, "redis", 1.5, 420 * M, "service:redis-server.service", "/usr/bin/redis-server 127.0.0.1:6379"),
                  P(1200, "root", 3, 310 * M, "container:emqx", "/opt/emqx/erts-14/bin/beam.smp -- -root /opt/emqx"),
                  P(1300, "caddy", 0.4, 60 * M, "service:caddy.service", "/usr/bin/caddy run --environ --config /etc/caddy/Caddyfile"),
                  P(1400, "deploy", 0.2, 9 * M, "session:1000", "-bash"),
                  P(1401, "www-data", 0, 0, "service:php8.3-fpm.service", "[php-fpm8.3] <defunct>", { state: "Z", ppid: 950 }),
                  P(15, "root", 0.3, 0, "kernel", "[kworker/0:1]", { ppid: 2 }),
                ];
            const groups = {};
            for (const p of procs) {
              const [kind, name = ""] = p.group.includes(":") ? p.group.split(/:(.*)/s) : [p.group];
              const g = (groups[p.group] ||= { key: p.group, kind: kind === "cmd" ? "other" : kind, name, label: kind === "service" ? name.replace(/\.service$/, "") : kind === "session" ? "sessioni di deploy" : kind === "kernel" ? "thread del kernel" : name, cpu: 0, rss: 0, swap: 0, count: 0 });
              g.cpu += p.cpu; g.rss += p.rss; g.swap += p.swap; g.count++;
            }
            const total = mac ? 16 * G : 8 * G;
            return {
              kind: "frame", t: Date.now(), cores: mac ? 10 : 4, load: mac ? [2.1, 2.4, 2.2] : [2.4, 2.1, 1.8], mac,
              cpu: mac ? { user: 9 + 4 * w, system: 5, iowait: 0, steal: 0, idle: 86 - 4 * w, known: true } : { user: 31 + 8 * w, system: 7, iowait: 4, steal: 1.2, idle: 57 - 8 * w, known: true },
              mem: mac
                ? { total, available: 5.2 * G, segments: [{ key: "apps", label: "app", bytes: 7.3 * G }, { key: "wired", label: "kernel (wired)", bytes: 2.4 * G }, { key: "compressed", label: "compressa", bytes: 1.1 * G }, { key: "cache", label: "cache dei file", bytes: 4.6 * G }, { key: "free", label: "libera", bytes: 0.6 * G }], swapTotal: 2 * G, swapUsed: 0.4 * G, pressure: "normale" }
                : { total, available: 1.1 * G, segments: [{ key: "apps", label: "programmi", bytes: 5.6 * G }, { key: "shared", label: "condivisa e tmpfs", bytes: 0.2 * G }, { key: "kernel", label: "kernel", bytes: 0.3 * G }, { key: "cache", label: "cache dei file", bytes: 1.5 * G }, { key: "free", label: "libera", bytes: 0.4 * G }], swapTotal: 2 * G, swapUsed: 0.5 * G, pressure: null },
              psi: mac ? null : { cpu: 12.4, memory: 3.1, io: 1.8 },
              groups: Object.values(groups).sort((x, y) => y.cpu - x.cpu), procs: procs.sort((x, y) => y.cpu - x.cpu),
              advisories: mac ? [] : [
                { id: "hog-901", label: "php al 99% da molto", detail: "PID 901 gira da 5 h 0 min e ha usato 4 h 36 min di CPU: un ciclo infinito, un job bloccato o un lavoro molto lungo. Guarda cosa sta facendo prima di fermarlo.", risk: "attenzione", command: "journalctl -u app-queue.service -n 100 --no-pager" },
                { id: "fpm-8.3", label: "PHP-FPM 8.3: fino a 50 figli da ~140 MB", detail: "Al massimo PHP-FPM 8.3 può chiedere ~6,8 GB su 8,0 GB di RAM: sotto carico la memoria finisce prima dei figli.", risk: "attenzione", command: "grep -H -E '^[[:space:]]*pm' /etc/php/8.3/fpm/pool.d/*.conf" },
                { id: "zombie", label: "1 processi zombie", detail: "Processi finiti che il padre non ha raccolto. Padre: php-fpm (PID 950).", risk: "info", command: "ps -o pid,ppid,stat,etime,args --ppid 950" },
              ],
            };
          };
          const t = setInterval(() => { if (!cbs[id]) return clearInterval(t); cbs[id]({ index: k, message: frame() }); k++; }, 300);
          window.__liveTimers = (window.__liveTimers || []).concat([t]);
          return null;
        }
        case "host_live_start": {
          const id = a.channel.id; let k = 0;
          const t = setInterval(() => {
            if (!cbs[id]) return clearInterval(t);
            cbs[id]({ index: k, message: { t: Date.now(), cpu: 25 + 20 * Math.sin(k / 4), iowait: 3 + 2 * Math.abs(Math.sin(k / 3)), memUsedPct: 70 + 3 * Math.sin(k / 9), swapUsedPct: 25, netRx: 2e5 + 1.5e5 * Math.abs(Math.sin(k / 5)), netTx: 8e4 + 6e4 * Math.abs(Math.cos(k / 6)), diskRead: 1e5 * Math.abs(Math.sin(k / 7)), diskWrite: 4e5 + 3e5 * Math.abs(Math.sin(k / 4)), load1: 1.2 } });
            k++;
          }, 200);
          window.__liveTimers = (window.__liveTimers || []).concat([t]);
          return null;
        }
        case "health_history": {
          const now = Math.floor(Date.now() / 1000); const n = 96; const step = (a.hours * 3600) / n;
          return Array.from({ length: n }, (_, i) => ({ ts: Math.round(now - (n - i) * step), level: "ok", latencyMs: 80, diskPct: a.id === "m1" ? 78 + (9 * i) / n : 40, loadPerCpu: 0.3 + 0.4 * Math.abs(Math.sin(i / 6)), memAvailPct: 20 - 6 * Math.sin(i / 10), redisMemPct: a.id === "r1" ? 30 + 5 * Math.sin(i / 8) : null, jobsPending: Math.round(10 + 30 * Math.abs(Math.sin(i / 5))), failed24h: 2 }));
        }
        case "multi_exec": await new Promise((r) => setTimeout(r, 200)); return a.ids.map((id, i) => i === 1
          ? { id, name: "cliente B / MySQL", command: a.command, exitCode: null, stdout: "", stderr: "", truncated: false, elapsedMs: 15000, error: "timeout connettendo a cliente-b.example:22 via SSH" }
          : { id, name: id === "m1" ? "demo / Demo MySQL" : `demo / ${id}`, command: a.command.split("{app}").join("/var/www/app"), exitCode: 0, stdout: "Filesystem      Size  Used Avail Use% Mounted on\n/dev/sda1        80G   61G   19G  77% /", stderr: "", truncated: false, elapsedMs: 420 + i * 100, error: null });
        case "prod_log_list": return [
          { id: 3, at: new Date(Date.now() - 600000).toISOString(), connId: "m1", connName: "Demo MySQL", action: "SQL", detail: "UPDATE settings SET value = '1' WHERE name = 'maintenance'", error: null, snapshots: 1 },
          { id: 2, at: new Date(Date.now() - 3600000).toISOString(), connId: "m1", connName: "Demo MySQL", action: "File salvato", detail: "/var/www/app/.env", error: null },
          { id: 1, at: new Date(Date.now() - 86400000).toISOString(), connId: "r1", connName: "Demo Redis", action: "Redis", detail: "db 0: DEL laravel_cache:settings", error: "NOPERM this user has no permissions" }].filter((e) => !a.connId || e.connId === a.connId);
        case "prod_log_clear": return 3;
        case "notify_if_background": window.__notified = (window.__notified || []).concat([[a.title, a.body]]); return false;
        case "multi_query": return { result: { columns: [{ name: "cliente", typeName: "TEXT" }, { name: "falliti", typeName: "BIGINT" }, { name: "ultimo", typeName: "DATETIME" }], rows: [["demo / Demo MySQL", "3", "2026-11-05 09:00:00"]], rowsAffected: 0, truncated: false },
          perConnection: [{ id: "m1", name: "demo / Demo MySQL", rows: 1, elapsedMs: 80, error: null, truncated: false }, { id: "x1", name: "cliente B / MySQL", rows: 0, elapsedMs: 15000, error: "timeout connessione SSH", truncated: false }] };
        case "schema_diff": return { onlyInA: ["failed_jobs"], onlyInB: ["old_stuff"], identical: 41, script: "ALTER TABLE `jobs` MODIFY COLUMN `queue` varchar(255) NOT NULL;\n-- ALTER TABLE `jobs` DROP COLUMN `extra`; -- presente solo in B\n",
          changed: [{ table: "jobs", columns: [{ column: "queue", change: "changed", a: { name: "queue", dataType: "varchar(255)", nullable: false, default: null }, b: { name: "queue", dataType: "varchar(100)", nullable: false, default: null } }, { column: "extra", change: "extra", a: null, b: { name: "extra", dataType: "int", nullable: true, default: null } }], indexes: [{ index: "jobs_queue_index", change: "missing", a: "(queue)", b: null }] }] };
        case "schema_columns": return { jobs: ["id", "queue", "payload"], failed_jobs: ["id", "uuid", "exception"] };
        case "history_list": return [{ id: 2, sql: "SELECT * FROM failed_jobs WHERE failed_at > NOW() - INTERVAL 1 DAY", schema: "app", ranAt: "2026-11-05 20:10:00", elapsedMs: 42, rows: 3, error: null }, { id: 1, sql: "SELEC 1", schema: null, ranAt: "2026-11-05 20:00:00", elapsedMs: 3, rows: 0, error: "syntax error" }];
        case "saved_list": return [{ id: "s1", connId: null, name: "Falliti 24h", sql: "SELECT COUNT(*) FROM failed_jobs", updatedAt: "" }];
        case "saved_upsert": return { ...a.query, id: "s2" };
        case "preview_alter": return a.ops.map((o) => "ALTER TABLE `app`.`jobs` -- " + o.op + " " + (o.name || o.def?.name || ""));
        case "import_preview": return { delimiter: ";", headers: ["id", "Queue", "extra"], rows: [["1", "default", "x"], ["2", "mqtt", "y"]], size: 123456 };
        case "search_start": {
          const id = a.channel.id;
          const send = (m, i) => cbs[id]?.({ index: i, message: m });
          setTimeout(() => send({ event: "progress", done: 0, total: 2, table: "jobs" }, 0), 50);
          setTimeout(() => send({ event: "match", table: "jobs", columns: ["queue"], result: { columns: [{ name: "id", typeName: "BIGINT" }, { name: "queue", typeName: "VARCHAR" }], rows: [["1", "default"], ["7", "default-low"]], rowsAffected: 0, truncated: false } }, 1), 100);
          setTimeout(() => send({ event: "done", tables: 2, matches: 2, elapsedMs: 340, cancelled: false }, 2), 150);
          return null;
        }
        case "redis_bulk_preview": return { count: 1200, complete: true, sample: Array.from({ length: 8 }, (_, i) => s(`laravel_cache:user:${i}`)) };
        case "redis_analyze_start": {
          const id = a.channel.id; const send = (m, i) => cbs[id]?.({ index: i, message: m });
          setTimeout(() => send({ event: "progress", scanned: 500, total: 48 }, 0), 50);
          setTimeout(() => send({ event: "done", report: { scanned: 48, totalKeys: 48, bytes: 52428800, noTtl: 40, sampled: false, memoryUsage: true,
            prefixes: [{ prefix: "laravel_cache:user:*", keys: 1200, bytes: 41943040, noTtl: 1200, types: { string: 1200 } }, { prefix: "app:session:*", keys: 300, bytes: 8388608, noTtl: 0, types: { hash: 300 } }, { prefix: "laravel_database_queues:default", keys: 1, bytes: 2097152, noTtl: 1, types: { list: 1 } }],
            biggest: [{ key: s("laravel_database_queues:default"), kind: "list", bytes: 2097152, ttlMs: -1 }, { key: s("laravel_cache:settings"), kind: "string", bytes: 65536, ttlMs: -1 }] } }, 1), 120);
          return null;
        }
        case "redis_laravel_queues": return [{ prefix: "laravel_database_", name: "default", pending: 12, reserved: 1, delayed: 3 }, { prefix: "laravel_database_", name: "mqtt", pending: 0, reserved: 0, delayed: 0 }];
        case "redis_queue_jobs": return { total: 2, jobs: [
          { payload: s('{"uuid":"u1","displayName":"App\\\\Jobs\\\\SyncOrders","attempts":0,"pushedAt":"1730838000.1","data":{"command":"x"}}'), job: "App\\Jobs\\SyncOrders", uuid: "u1", attempts: 0, pushedAt: 1730838000.1, score: null,
            command: 'O:19:"App\\Jobs\\SyncOrders":2:{s:8:"\u0000*\u0000order";i:42;s:5:"queue";s:7:"default";}' },
          { payload: s('{"uuid":"u2"}'), job: "App\\Jobs\\Mqtt", uuid: "u2", attempts: 1, pushedAt: 1730838100, score: null, command: null }] };
        case "mqtt_stream": {
          const id = a.channel.id;
          window.__mqttCb = (msgs) => cbs[id]?.({ index: (window.__mqttIdx = (window.__mqttIdx ?? -1) + 1), message: msgs });
          const m = (topic, text, extra = {}) => ({ type: "msg", topic, payload: s(text), qos: 0, retain: false, atMs: Date.now(), ...extra });
          setTimeout(() => window.__mqttCb([
            m("fabbrica/linea1/stato", '{"stato":"marcia","pezzi":1284,"velocita":42.5}', { retain: true, qos: 1 }),
            m("fabbrica/linea2/stato", '{"stato":"fermo","causa":"cambio formato"}', { retain: true, qos: 1 }),
            m("fabbrica/linea1/temperatura", "71.4"),
            m("fabbrica/linea1/temperatura", "71.9"),
            m("fabbrica/linea2/temperatura", "64.0"),
            m("fabbrica/linea1/allarmi", '{"codice":"E204","testo":"porta di sicurezza aperta"}', { qos: 2, props: { contentType: "application/json", userProperties: [["origine", "plc-1"]] } }),
            m("$SYS/broker/clients/connected", "12", { retain: true }),
          ]), 150);
          return null;
        }
        case "influx_buckets": return [{ name: "app", system: false, retentionSecs: 0 }, { name: "archivio", system: false, retentionSecs: 0 }, { name: "_monitoring", system: true, retentionSecs: 604800 }, { name: "_tasks", system: true, retentionSecs: 259200 }];
        case "influx_schema": {
          const r = a.req;
          if (r.what === "measurements") return ["monitorMessage", "oeeDataPoint", "piecesDeclaration", "rawMessage"];
          if (r.what === "fields") return r.measurement === "oeeDataPoint" ? ["oee", "oee_availability", "oee_performance", "oee_quality", "pezzi_tot"] : ["nota", "pezzi_scarto", "pezzi_tot"];
          if (r.what === "tags") return ["macchina", "sezione", "tipologia"];
          const presse = (r.filters || []).some(([k, v]) => k === "sezione" && v.length === 1 && v[0] === "presse");
          return { macchina: presse ? ["M1", "M2"] : ["M1", "M2", "M3"], sezione: ["presse", "torni"], tipologia: ["rpm"] }[r.tag] || [];
        }
        case "influx_query": await new Promise((r) => setTimeout(r, 120)); if (/\bto\s*\(/.test(a.flux)) throw { kind: "other", message: "sola lettura: la funzione to() scrive dati e non è ammessa" }; return influxResult(a.flux);
        case "mqtt_status": return { connected: true, error: null, subscriptions: window.__mqttSubs || [] };
        case "mqtt_subscribe": window.__mqttSubs = [...(window.__mqttSubs || []).filter(([t]) => !a.filters.some(([f]) => f === t)), ...a.filters]; return { connected: true, error: null, subscriptions: window.__mqttSubs };
        case "mqtt_unsubscribe": window.__mqttSubs = (window.__mqttSubs || []).filter(([t]) => !a.topics.includes(t)); return { connected: true, error: null, subscriptions: window.__mqttSubs };
        case "mqtt_publish": {
          window.__mqttSent = [{ id: String(Date.now()), connId: a.id, kind: "sent", data: a.message }, ...(window.__mqttSent || []).filter((x) => JSON.stringify(x.data) !== JSON.stringify(a.message))].slice(0, 50);
          setTimeout(() => window.__mqttCb?.([{ type: "msg", topic: a.message.topic, payload: s(a.message.payload), qos: a.message.qos, retain: a.message.retain, atMs: Date.now() }]), 50);
          return null;
        }
        case "mqtt_items": {
          if (a.kind === "sent") return window.__mqttSent || [];
          window.__mqttItems = window.__mqttItems || [
            { id: "t1", connId: "q1", kind: "topic", data: { topic: "fabbrica/#", qos: 1, color: "#0284c7", active: true } },
            { id: "p1", connId: null, kind: "template", data: { name: "Riavvia linea", topic: "fabbrica/linea1/comando", payload: '{"azione":"riavvia"}', encoding: "text", qos: 1, retain: false } },
          ];
          return window.__mqttItems.filter((x) => x.kind === a.kind);
        }
        case "mqtt_item_save": { const it = { ...a.item, id: a.item.id || String(Date.now()) }; window.__mqttItems = [...(window.__mqttItems || []).filter((x) => x.id !== it.id), it]; return it; }
        case "api_items": {
          const kv = (key, value) => ({ key, value, enabled: true });
          const req = (id, parentId, name, method, url, extra = {}) => ({ id, serverId: a.serverId, kind: "request", data: { name, parentId, sort: Number(id.slice(1)), method, url, params: [], headers: [kv("Accept", "application/json")], body: { type: "none" }, auth: { type: "inherit" }, via: "auto", timeoutMs: null, followRedirects: true, tlsInsecure: false, ...extra } });
          window.__apiItems = window.__apiItems || [
            { id: "f1", serverId: a.serverId, kind: "folder", data: { name: "Ordini", parentId: null, sort: 1, auth: { type: "bearer", token: "{{token}}", prefix: "" } } },
            { id: "f2", serverId: a.serverId, kind: "folder", data: { name: "Magazzino", parentId: null, sort: 2 } },
            req("r1", "f1", "Elenco ordini", "GET", "{{base_url}}/api/ordini", { params: [kv("stato", "aperto"), kv("per_page", "20")] }),
            req("r2", "f1", "Crea ordine", "POST", "{{base_url}}/api/ordini", { body: { type: "json", text: '{\n  "cliente_id": 42,\n  "righe": [{ "articolo": "DEMO-001", "quantita": 3 }]\n}' } }),
            req("r3", "f1", "Annulla ordine", "DELETE", "{{base_url}}/api/ordini/1001"),
            req("r4", "f2", "Giacenze", "GET", "{{base_url}}/api/giacenze"),
            req("r5", null, "Stato del servizio", "GET", "http://localhost:8080/health", { health: { enabled: true, expect: "2xx", maxMs: 1500, contains: "\"ok\"", envId: null } }),
            { id: "e1", serverId: a.serverId, kind: "env", data: { name: "Demo", sort: 1, vars: [kv("base_url", "https://demo.example.test"), { key: "token", value: "", enabled: true, secret: true }] } },
          ];
          return window.__apiItems.filter((x) => x.serverId === a.serverId || !x.serverId);
        }
        case "api_items_save": { const saved = a.items.map((it) => ({ ...it, id: it.id || String(Date.now() + Math.random()) })); window.__apiItems = [...(window.__apiItems || []).filter((x) => !saved.some((s) => s.id === x.id)), ...saved]; return saved; }
        case "api_items_delete": window.__apiItems = (window.__apiItems || []).filter((x) => !a.ids.includes(x.id)); return null;
        case "api_history": return [];
        case "api_send": {
          const body = JSON.stringify({ data: [{ id: 1001, cliente: "Cliente Demo", stato: "aperto", totale: 128.5 }, { id: 1002, cliente: "Esempio Srl", stato: "aperto", totale: 64 }], meta: { total: 2, per_page: 20 } });
          return { status: 200, statusText: "OK", httpVersion: "HTTP/1.1", headers: [["content-type", "application/json"], ["cache-control", "no-cache, private"], ["x-ratelimit-remaining", "59"]], body, bodyBase64: false, size: body.length, truncated: false, elapsedMs: 84, ttfbMs: 80, url: "https://demo.example.test/api/ordini?stato=aperto&per_page=20", redirects: [], via: "server", at: new Date().toISOString() };
        }
        case "mqtt_item_delete": window.__mqttItems = (window.__mqttItems || []).filter((x) => x.id !== a.id); return null;
        case "laravel_env_resources": return [
          { kind: "mysql", name: "app", host: "127.0.0.1", port: 3306, username: "app", database: "app", redisDb: null, password: "x", mqtt: null, source: "DB_*", exists: true },
          { kind: "mysql", name: "report", host: "10.0.0.5", port: 3306, username: "ro", database: "report", redisDb: null, password: "x", mqtt: null, source: "REPORT_DB_*", exists: false },
          { kind: "redis", name: "redis", host: "127.0.0.1", port: 6379, username: "", database: null, redisDb: 0, password: null, mqtt: null, source: "REDIS_*", exists: true },
          { kind: "mqtt", name: "mqtt", host: "127.0.0.1", port: 1883, username: "app", database: null, redisDb: null, password: "x", mqtt: { tls: false }, source: "MQTT_*", exists: false },
        ];
        case "laravel_migrations": return { ran: [["2026_10_20_120000_add_turno_to_produzione", 12], ["2026_10_20_110000_create_fermi_table", 12], ["2026_09_02_090000_add_index_jobs_queue", 11], ["2024_01_01_000000_create_jobs_table", 1], ["2014_10_12_000000_create_users_table", 1]], pending: ["2026_11_05_100000_add_linea_to_ordini"], filesNote: null };
        case "laravel_artisan_list": return [
          { name: "queue:retry", description: "Retry a failed queue job", arguments: [{ name: "id", required: false, array: true, description: "The ID of the failed job or \"all\"" }], options: [{ name: "queue", shortcut: null, acceptValue: true, valueRequired: true, description: "Retry all of the failed jobs for the specified queue", default: null }, { name: "range", shortcut: null, acceptValue: true, valueRequired: true, description: "Range of job IDs (numeric) to be retried (e.g. 1-5)", default: null }] },
          { name: "queue:failed", description: "List all of the failed queue jobs", arguments: [], options: [] },
          { name: "app:sync-ordini", description: "Sincronizza gli ordini dal gestionale", arguments: [{ name: "data", required: false, array: false, description: "Giorno da sincronizzare (YYYY-MM-DD)" }], options: [{ name: "force", shortcut: "f", acceptValue: false, valueRequired: false, description: "Anche gli ordini già sincronizzati", default: null }] },
          { name: "cache:clear", description: "Flush the application cache", arguments: [{ name: "store", required: false, array: false, description: "The name of the store you would like to clear" }], options: [] },
        ];
        case "laravel_app_state": return { down: false, horizon: "running" };
        case "laravel_artisan_action": return { ok: true, output: a.action === "schedule:list" ? "  0 * * * *    php artisan app:sync-ordini ...... Next Due: 12 minutes from now\n  */5 * * * *  php artisan queue:prune-failed ...... Next Due: 2 minutes from now\n  0 3 * * *    php artisan backup:run ............. Next Due: 14 hours from now" : "   INFO  Horizon is running." };
        case "redis_pubsub_channels": return [["events", 2], ["notifications:42", 1]];
        case "redis_pubsub_start": {
          const id = a.channel.id;
          setTimeout(() => cbs[id]?.({ index: 0, message: [{ channel: "events", pattern: null, payload: s('{"event":"login","user":12}'), atMs: Date.now() }, { channel: "notifications:42", pattern: "notifications:*", payload: s("nuovo ordine"), atMs: Date.now() }] }), 100);
          return null;
        }
        case "list_users": return { columns: ["user", "host", "plugin", "account_locked", "password_expired", "password_last_changed"].map((n) => ({ name: n, typeName: "VARCHAR" })), rows: [["root", "%", "caching_sha2_password", "N", "N", "2026-10-01 10:00:00"], ["app", "%", "caching_sha2_password", "N", "N", "2026-10-01 10:00:00"], ["backup", "10.0.%", "caching_sha2_password", "Y", "N", "2026-09-01 10:00:00"]], rowsAffected: 0, truncated: false };
        case "user_caps": return { flavor: "mysql", version: "8.4.3", currentUser: "app", currentHost: "%", canManage: false, canGrant: false, plugins: ["caching_sha2_password", "mysql_native_password"], roles: [], databases: [] };
        case "user_privileges": return { entries: [{ scope: { type: "database", db: "app" }, privs: ["SELECT", "INSERT", "UPDATE", "DELETE"], grantable: [] }, { scope: { type: "table", schema: "app", table: "jobs" }, privs: ["SELECT"], grantable: ["SELECT"] }], grants: ["GRANT USAGE ON *.* TO `backup`@`10.0.%`", "GRANT SELECT, INSERT, UPDATE, DELETE ON `app`.* TO `backup`@`10.0.%`"], memberOf: [] };
        case "preview_user_ops": return a.ops.map((o) => ({ display: o.type === "create" ? "CREATE USER '" + o.user + "'@'" + o.host + "' IDENTIFIED BY '••••'" : o.type.toUpperCase() + " " + JSON.stringify(o.privs || o.user) }));
        case "apply_user_ops": return 1;
        case "fs_open": if (a.fsId === "local") return { protocol: "local", home: "/Users/utente", start: "/Users/utente", server: "Questo Mac", canChmod: true }; return { protocol: "sftp", home: "/home/deploy", start: a.fsId.startsWith("ssh:") ? "/var/www/app" : "/var/www", server: "deploy@demo.example", canChmod: true };
        case "local_open_with_apps": return [{ name: "Visual Studio Code", path: "/Applications/Visual Studio Code.app", icon: null, default: true }, { name: "TextEdit", path: "/System/Applications/TextEdit.app", icon: null, default: false }];
        case "local_open": case "local_reveal": case "local_quicklook": return null;
        case "local_duplicate": return a.paths.map((x) => x.replace(/(\.[^./]+)?$/, " copia$1"));
        case "fs_copy": return a.paths.map((x) => (x.slice(0, x.lastIndexOf("/")) === a.destDir ? a.destDir + "/" + x.split("/").pop().replace(/(\.[^./]+)?$/, " copia$1") : a.destDir + "/" + x.split("/").pop()));
        case "fs_dir_size": return { bytes: 52_428_800, files: 1234, onDisk: true };
        case "fs_compress": return a.paths[0] + (a.format === "zip" ? ".zip" : ".tar.gz");
        case "fs_extract": return a.path.replace(/\.(zip|tar\.gz|tgz)$/i, "");
        case "local_compress": return a.paths.length === 1 ? a.paths[0] + ".zip" : a.paths[0].replace(/[^/]+$/, "Archivio.zip");
        case "fs_list": {
          const f = (name, dir, size, mode, owner, extra = {}) => ({ name, path: (a.path === "/" ? "" : a.path) + "/" + name, dir, link: false, size, modified: 1762430000 - size, mode, owner, group: owner, ...extra });
          if (/missing/.test(a.path)) throw { kind: "other", message: "permesso negato: " + a.path + " (l'utente SSH non ha accesso)" };
          return [f("storage", true, 0, 0o775, "www-data"), f("public", true, 0, 0o755, "deploy"), f(".env", false, 1834, 0o600, "www-data"), f("composer.json", false, 2210, 0o644, "deploy"), f("artisan", false, 1686, 0o755, "deploy"), f("routes.php", false, 812, 0o644, "deploy"), f(".env.example", false, 700, 0o644, "deploy"), f("README.md", false, 640, 0o644, "deploy"), f("logo.png", false, 120, 0o644, "deploy"), f("docker-compose.yml", false, 300, 0o644, "deploy"), f("current", true, 0, 0o777, "deploy", { link: true, target: "releases/42" }), f("laravel.log", false, 48_000_000, 0o664, "www-data")];
        }
        case "fs_read_text": {
          const name = a.path.split("/").pop();
          const T = {
            "composer.json": '{\n  "name": "acme/app",\n  "type": "project",\n  "license": "MIT",\n  "minimum-stability": "stable",\n  "require": { "php": "^8.3" }\n}\n',
            ".env": "APP_NAME=Demo\r\nAPP_ENV=production\r\nAPP_KEY=base64:abc\r\nDB_HOST=127.0.0.1\r\nDB_HOST=10.0.0.4\r\n",
            ".env.example": "APP_NAME=Laravel\nAPP_ENV=local\nAPP_KEY=\nDB_HOST=127.0.0.1\nMAIL_MAILER=smtp\nQUEUE_CONNECTION=redis\n",
            "routes.php": "<?php\n\nuse Illuminate\\Support\\Facades\\Route;\n\nRoute::get('/', function () { return view('welcome'); });\nRoute::middleware(['auth'])->group(function(){ Route::get('/orders', [OrderController::class,'index'])->name('orders'); });\n",
            "README.md": "# Demo app\n\nGestione **logistica** per i clienti.\n\n_Reproduced_ = I triggered it live; _opt-in_ = needs config. __Grassetto__, snake_case_name, failed_jobs, ~~vecchio~~, \\_letterale\\_ e `code_x_`.\n\n## Avvio\n\n- `php artisan serve`\n- `php artisan queue:work`\n\n> [!TIP]\n> Le code girano come servizi systemd.\n",
            "docker-compose.yml": "services:\n  app:\n    image: php:8.3\n   ports: [80]\n",
            "laravel.log": Array.from({ length: 40 }, (_, i) => i % 7 === 3 ? `[2026-11-07 10:${String(i).padStart(2, "0")}:00] production.ERROR: SQLSTATE[HY000] [2002] Connection refused {"exception":"[object] (PDOException(code: 2002))"}\n[stacktrace]\n#0 /var/www/app/vendor/laravel/framework/src/Illuminate/Database/Connectors/Connector.php(65): PDO->__construct()\n` : i % 5 === 1 ? `[2026-11-07 10:${String(i).padStart(2, "0")}:00] production.WARNING: Coda mqtt lenta: 412 job in attesa\n` : `[2026-11-07 10:${String(i).padStart(2, "0")}:00] production.INFO: Ordine ${1000 + i} sincronizzato\n`).join(""),
          };
          const text = T[name] ?? "APP_NAME=Demo\nAPP_ENV=production\n";
          const big = name === "laravel.log";
          const saved = (window.__files || {})[a.path];
          window.__sizes = { ...(window.__sizes || {}), [a.path]: saved !== undefined ? saved.length : (T[name] ?? "APP_NAME=Demo\nAPP_ENV=production\n").length };
          if (saved !== undefined) return { text: saved, size: saved.length, truncated: false, binary: false, offset: 0, modified: 1762430000 + (window.__mtime || 0) };
          return { text: big ? "…riga tagliata\n" + text : text, size: big ? 48_000_000 : text.length, truncated: big, binary: false, offset: big && a.tail ? 47_000_000 : 0, modified: 1762430000 + (window.__mtime || 0) };
        }
        // Seriale: two adapters and a board that answers AT commands («OK») and echoes the rest.
        case "serial_ports": return [{ path: "/dev/cu.usbserial-A10KXYZ", hint: "USB seriale (FTDI o Prolific) · A10KXYZ", open: !!(window.__serial || {})["/dev/cu.usbserial-A10KXYZ"] }, { path: "/dev/cu.usbmodem14101", hint: "USB CDC (Arduino, ESP32, modem)", open: !!(window.__serial || {})["/dev/cu.usbmodem14101"] }];
        case "serial_open": {
          window.__serial = window.__serial || {};
          if (Object.values(window.__serial).some((x) => x.path === a.config.path && x.id !== a.id)) throw { kind: "other", message: `${a.config.path} è già aperta in un'altra scheda` };
          const ch = a.channel.id ?? Number(String(a.channel).replace("__CHANNEL__:", ""));
          const p = { id: a.id, path: a.config.path, i: 0, ch };
          p.emit = (dir, bytes) => cbs[p.ch]?.({ index: p.i++, message: { type: "data", ts: Date.now(), dir, b64: btoa(String.fromCharCode(...bytes)) } });
          window.__serial[a.config.path] = p;
          window.__serialById = { ...(window.__serialById || {}), [a.id]: p };
          setTimeout(() => p.emit("rx", Array.from(new TextEncoder().encode("\r\nESP-ROM:esp32s3\r\nready\r\n"))), 80);
          return null;
        }
        case "serial_write": {
          const p = (window.__serialById || {})[a.id];
          if (!p) throw { kind: "other", message: "porta seriale non aperta" };
          const bytes = Array.from(atob(a.b64), (ch) => ch.charCodeAt(0));
          window.__serialSent = [...(window.__serialSent || []), bytes];
          if (!a.typed) p.emit("tx", bytes);
          const text = String.fromCharCode(...bytes);
          setTimeout(() => p.emit("rx", Array.from(new TextEncoder().encode(/^AT/.test(text) ? "\r\nOK\r\n" : bytes[0] === 1 ? "" : text)).concat(bytes[0] === 1 ? [1, 3, 2, 0, 0x2a, 0x38, 0x59] : [])), 60);
          return null;
        }
        case "serial_signal": window.__serialSignals = [...(window.__serialSignals || []), a]; return { cts: true, dsr: a.dtr !== false, cd: false, ri: false };
        case "serial_reconfigure": window.__serialBaud = a.config.baud; return null;
        case "serial_log": window.__serialLog = a.path; return null;
        case "serial_history": return [];
        case "serial_close": { const p = (window.__serialById || {})[a.id]; if (p) { delete window.__serial[p.path]; delete window.__serialById[a.id]; } return null; }
        case "serial_profiles": return window.__serialProfiles || [];
        case "serial_profiles_save": window.__serialProfiles = a.profiles; return null;
        case "term_open": {
          window.__terms = window.__terms || {};
          const t = { id: a.channel.id, i: 0, line: "", local: a.connId === "local" };
          window.__terms[a.termId] = t;
          if (a.tmux) window.__tmuxOpen = { ...(window.__tmuxOpen || {}), [a.termId]: a.tmux };
          // Claude Code in the project's session asks for bracketed paste, as the real one does.
          if (a.tmux === "progetto-acme") setTimeout(() => t.send("\x1b[?2004h"), 80);
          // A Claude Code of this Mac running in a tab of Questo Mac (the free «Prompt»).
          if (a.connId === "local" && window.__localClaude) setTimeout(() => t.send("\x1b[?2004h"), 120);
          const send = (text) => cbs[t.id]?.({ index: t.i++, message: { type: "data", b64: btoa(unescape(encodeURIComponent(text))) } });
          t.send = send;
          if (a.connId === "local") setTimeout(() => send(`\x1b]1337;ConnectorPid=4242\x07Last login: Sun Nov  8 09:12:44 on ttys001\r\n\x1b[1mutente@MacBook-Pro\x1b[0m ${a.cwd ? a.cwd.split("/").pop() : "~"} % `), 50);
          else setTimeout(() => send(`\x1b]1337;ConnectorPid=4242\x07Welcome to Ubuntu 24.04 LTS\r\n${a.cwd ? "" : ""}\x1b[1;32mdeploy@demo\x1b[0m:\x1b[1;34m${a.cwd || "~"}\x1b[0m$ `), 50);
          return null;
        }
        case "term_write": {
          const t = (window.__terms || {})[a.termId];
          if (!t) throw { kind: "other", message: "terminale chiuso" };
          window.__typed = (window.__typed || "") + a.data;
          for (const ch of a.data) {
            if (ch === "\r") { t.send(`\r\n${t.line ? `eseguito: ${t.line}\r\n` : ""}\x1b[1;32mdeploy@demo\x1b[0m:~$ `); t.line = ""; }
            else { t.line += ch; t.send(ch); }
          }
          return null;
        }
        case "claude_sessions_list": return window.__claudeSessions || [];
        case "local_foreground": return window.__fg ?? "claude";
        case "term_close": delete (window.__terms || {})[a.termId]; return null;
        case "term_cwd": return "/var/www/app";
        case "git_status": {
          if (!a.dir.startsWith("/var/www")) return { kind: "none", top: "", branch: null, head: null, detached: false, upstream: null, ahead: 0, behind: 0, files: [], stashes: 0, operation: null, userName: "", userEmail: "", sshUser: "deploy", owner: "", remote: null, untrackedAll: false };
          const f = (path, x, y, extra = {}) => ({ path, orig: null, x, y, conflict: false, untracked: false, ...extra });
          return { kind: "repo", top: "/var/www", branch: "main", head: "4f2a91c0d", detached: false, upstream: "origin/main", ahead: 1, behind: 2, stashes: 1, operation: null, userName: "Mario", userEmail: "mario@example.com", sshUser: "deploy", owner: "deploy", remote: "origin", untrackedAll: a.untrackedAll,
            files: [f("app/Jobs/SyncOrders.php", "M", " "), f("config/queue.php", " ", "M"), f(".env.example", " ", "M"), f("routes/api.php", "M", "M"), f("storage/report-novembre.csv", "?", "?", { untracked: true })] };
        }
        case "git_text": {
          const base = "<?php\n\nreturn [\n    'default' => env('QUEUE_CONNECTION', 'sync'),\n    'retry_after' => 90,\n];\n";
          if (a.rev === null) return { text: base.replace("'sync'", "'redis'").replace("90", "600"), binary: false, tooBig: false, missing: false };
          return { text: base, binary: false, tooBig: false, missing: false };
        }
        case "git_log": return Array.from({ length: 14 }, (_, i) => ({ hash: `${(0x4f2a91c + i * 7919).toString(16)}0000000000000000000000000000000`.slice(0, 40), short: (0x4f2a91c + i * 7919).toString(16).slice(0, 7), author: ["Paolo Neri", "Marta Riva", "Giulio Bassi"][i % 3], email: "dev@example.com", time: 1762430000 - i * 52000, parents: i === 13 ? [] : ["abc1234"], refs: i === 0 ? "HEAD -> main" : i === 2 ? "origin/main, tag: v2.4.0" : "", subject: ["Coda ordini: retry dopo 10 minuti", "Report mensile in CSV", "Merge branch 'feature/mqtt'", "MQTT: riconnessione automatica", "Fix fuso orario nei log", "Aggiorna dipendenze", "Dashboard: nuovi KPI", "Importazione listini", "Pulizia job falliti", "API: paginazione ordini", "Test per SyncOrders", "Config Horizon", "README", "Primo commit"][i] }));
        case "git_commit_files": return [{ status: "M", path: "app/Jobs/SyncOrders.php", orig: null }, { status: "M", path: "config/queue.php", orig: null }, { status: "A", path: "tests/Jobs/SyncOrdersTest.php", orig: null }];
        case "git_refs": return [
          { kind: "local", name: "main", commit: "4f2a91c", upstream: "origin/main", ahead: 1, behind: 2, gone: false, time: 1762430000, current: true, subject: "Coda ordini: retry dopo 10 minuti" },
          { kind: "local", name: "feature/listini", commit: "9e01b27", upstream: "origin/feature/listini", ahead: 0, behind: 0, gone: false, time: 1762000000, current: false, subject: "Importazione listini" },
          { kind: "remote", name: "origin/main", commit: "77c3d10", upstream: null, ahead: 0, behind: 0, gone: false, time: 1762440000, current: false, subject: "Hotfix export" },
          { kind: "tag", name: "v2.4.0", commit: "5d1e2aa", upstream: null, ahead: 0, behind: 0, gone: false, time: 1761900000, current: false, subject: "Release 2.4.0" }];
        case "git_stashes": return [{ index: 0, time: 1762300000, message: "On main: prova timeout redis" }];
        case "git_blame": return [];
        case "git_preview": return "git " + a.action.type;
        // Assistente: a canned answer streamed in pieces (no Claude Code here).
        case "agent_detect_local": return "2.1.323 (Claude Code)";
        case "git_ai_context": return { text: "### Stage\ndiff --git a/config/queue.php b/config/queue.php\n-    'retry_after' => 90,\n+    'retry_after' => 600,\n", truncated: false };
        case "ai_ask": {
          const id = a.channel.id ?? Number(String(a.channel).replace("__CHANNEL__:", ""));
          const answers = {
            commitMessage: "Coda: retry_after a 10 minuti e connessione Redis\n\n- i job di SyncOrders durano più di 90 s e venivano ripresi due volte\n- la coda predefinita passa da sync a redis",
            shellCommand: "```bash\ndu -ah /var/log 2>/dev/null | sort -rh | head -10\n```\n",
            logAnalysis: "### Errori\n\n1. **ERROR connection refused emqx:1883** (1 volta): il servizio MQTT non raggiunge il broker.\n\n### Cosa controllare\n\n```bash\nsystemctl status emqx\nnc -zv emqx 1883\n```",
            sqlGenerate: "SELECT queue, COUNT(*) AS in_coda, MIN(FROM_UNIXTIME(created_at)) AS piu_vecchio\nFROM jobs\nWHERE created_at >= UNIX_TIMESTAMP(NOW() - INTERVAL 7 DAY)\nGROUP BY queue\nORDER BY in_coda DESC;",
            sqlFix: "SELECT queue FROM jobs;",
            sqlPlan: "### Perché è lenta\n\n- `jobs` (j) viene letta **tutta** (`ALL`, ~48.000 righe) per il filtro `attempts > 0`.\n- Il join con `failed_jobs` usa un hash join senza indice su `queue`.\n\n### Cosa fare\n\n```sql\nCREATE INDEX jobs_attempts_queue_index ON jobs (attempts, queue);\n```",
            reviewDiff: "### Da controllare\n\n1. **routes/api.php** ha modifiche sia in stage sia fuori: il commit include solo quelle in stage.\n2. **config/queue.php**: con `retry_after` a 600 s un job bloccato viene ripreso solo dopo 10 minuti; verifica che il `timeout` del worker sia più basso:\n\n```bash\nphp artisan queue:work redis --timeout=540\n```\n\nNiente segreti né codice di debug nel diff.",
          };
          answers.newsDigest = "## In evidenza\n\n- **Le banche trascinano Piazza Affari**: il FTSE MIB chiude in rialzo, con i titoli bancari in testa dopo i conti trimestrali. [Mercati Oggi](https://example.com/n1)\n- **Tassi fermi**: la banca centrale lascia i tassi invariati e rimanda ogni decisione a gennaio. [Finanza24](https://example.com/n2)\n- **Energia in calo**: il prezzo del gas scende ai minimi del mese e pesa sui titoli delle utility. [Mercati Oggi](https://example.com/n3)\n\n### Titoli italiani\n\n- Due società industriali alzano le stime per il 2027. [Finanza24](https://example.com/n4)\n\n### Mercati esteri\n\n- Wall Street apre poco mossa in attesa dei dati sul lavoro. [World Markets](https://example.com/n5)";
          answers.newsArticle = "L'articolo racconta la seduta di ieri a Piazza Affari: il FTSE MIB ha chiuso in rialzo dell'1,2%, trainato dalle banche dopo i conti del trimestre.\n\n- Le utility hanno perso terreno con il calo del prezzo del gas.\n- Gli analisti citati si aspettano volatilità fino alla riunione della banca centrale.";
          answers.promptHints = JSON.stringify({ suggerimenti: [{ tipo: "domanda", testo: "Gli archiviati si vedono anche nella ricerca?", aggiunta: "Gli archiviati compaiono anche nella ricerca: <sì/no>." }] });
          answers.promptInterview = JSON.stringify({ domande: [{ domanda: "Chi può vedere gli archiviati?", perche: "permessi", opzioni: ["Tutti", "Solo gli admin"] }, { domanda: "Come verifico che funziona?", perche: "verifica", opzioni: [] }] });
          answers.promptRewrite = "Correggi il login: dopo il cambio password l'utente resta fuori.\n\n## Verifica\n\n- Un test che fallisce prima e passa dopo\n";
          answers.promptAnalyze = JSON.stringify({ problemi: [{ gravita: "bassa", problema: "Manca il browser", citazione: "" }, { gravita: "alta", problema: "Non dice quale login", citazione: "il login", proposta: "Il login è quello di <pagina>." }] });
          answers.ask = "La query conta i job in coda per ogni coda. Per vedere anche quelli falliti:\n\n```sql\nSELECT queue, COUNT(*) FROM failed_jobs GROUP BY queue;\n```";
          window.__aiRequests = [...(window.__aiRequests || []), a.request];
          const text = answers[a.request.task] ?? "Risposta di prova dell'Assistente.";
          const parts = text.match(/[\s\S]{1,24}/g);
          parts.forEach((t, i) => setTimeout(() => cbs[id]?.({ index: i, message: { event: "delta", text: t } }), 60 * (i + 1)));
          setTimeout(() => cbs[id]?.({ index: parts.length, message: { event: "done", text, costUsd: 0.004, ms: 2100 } }), 60 * (parts.length + 2));
          return null;
        }
        case "git_run": return { ok: true, output: "", needsTerminal: false, noIdentity: false, command: "" };
        case "tmux_sessions": return { installed: true, sessions: [...new Set(Object.values(window.__tmuxOpen || {}))].map((name) => ({ name, windows: 1, attached: 1, activity: 1762430000 })).concat([{ name: "deploy-notturno", windows: 3, attached: 0, activity: 1762420000 }]) };
        // «Multitasking»: a project only when a test sets window.__projects (keeps the manual unchanged).
        case "projects_list": return (window.__projects ?? []).map((x) => ({ ...x }));
        case "projects_save": { const c = { ...a.project, id: a.project.id || "p-" + Math.random().toString(36).slice(2, 8) }; window.__projects = [...(window.__projects ?? []).filter((x) => x.id !== c.id), c]; return c; }
        case "projects_repos": return ["~/projects/acme"];
        case "projects_status": {
          const now = Math.floor(Date.now() / 1000);
          const abs = "/home/deploy/projects/acme";
          if (!(window.__projects ?? []).length) return { now, tmux: true, panes: [], claude: [], repos: [] };
          return { now, tmux: true, panes: [{ session: "progetto-acme", attached: 1, activity: now - 5, pid: 100, path: abs, command: "claude" }],
            claude: [{ pid: 101, elapsed: 600, cwd: abs, session: "progetto-acme", lastActivity: now - 200, cpu: 0, background: false, job: null, name: null }],
            repos: a.paths.map((x) => ({ path: x, abs, exists: true, branch: "main", changes: 2 })) };
        }
        case "projects_files": return ["src/ClientList.tsx", "src/clients/api.ts", "README.md", "CLAUDE.md"];
        case "projects_brief": return { branch: "main", status: " M src/ClientList.tsx", log: "4f2a91c Clienti: colonna data", claudeMd: window.__claudeMd ?? "# Regole\n- i test con pnpm test" };
        case "projects_symbols": return [{ name: "ClientList", kind: "function", file: "src/ClientList.tsx", line: 5 }, { name: "Client", kind: "class", file: "app/Models/Client.php", line: 12 }];
        case "projects_append_claude_md": window.__claudeAppend = a.rules; window.__claudeMd = (window.__claudeMd ?? "# Regole\n- i test con pnpm test") + "\n" + a.rules.map((r) => `- ${r}`).join("\n"); return null;
        case "projects_active_pane": window.__panesAsked = (window.__panesAsked ?? 0) + 1; return window.__activePane ?? { command: "claude", inMode: false, shellMode: false };
        case "tmux_windows": return [{ index: 0, name: a.session === "progetto-acme" ? "claude" : "bash", active: true, panes: 1 }];
        case "tmux_kill": window.__tmuxKilled = [...(window.__tmuxKilled || []), a.name]; return null;
        // Updates: only when a test sets window.__mockUpdate (keeps the manual screenshots unchanged).
        case "team_status":
          if (!window.__mockUpdate) return null;
          return { settings: { ssh: { host: "team-server", port: 22, user: "deploy", auth: "agent" }, dir: "~/skipper-shared", displayName: "mario" }, joined: true, hasSshSecret: false, defaultDisplayName: "mario" };
        case "team_sync": return { added: [], updated: [], removed: [], conflicts: [], errors: [], reconnectIds: [] };
        // In the app QuickJS in the backend; here the browser of the tests runs it.
        case "recipe_transform": { const v = new Function("results", "vars", a.code && a.code.trim() ? a.code : "return results[0]")(a.results, a.vars ?? {}); return JSON.parse(JSON.stringify(v === undefined ? null : v)); }
        case "plugin:app|version": return window.__mockUpdate ? "1.2.0" : "1.46.0";
        // The updater plugin: an update only when a test sets window.__mockUpdate.
        case "plugin:updater|check":
          if (!window.__mockUpdate) return null;
          return { rid: 1, currentVersion: "1.2.0", version: "1.3.0", date: "2026-11-20 10:00:00.0 +00:00:00", rawJson: {},
            body: "### Aggiunto\n\n- **Terminale SSH** nelle connessioni con SSH.\n- **Aggiornamenti** segnalati dall'app.\n\n### Corretto\n\n- Messaggio più chiaro quando la connessione non riesce." };
        case "agent_detect": return [
          { agent: "opencode", version: "opencode v2.2.5", latest: "2.2.6", outdated: true, install: "curl -fsSL https://opencode.ai/v2/install | bash", update: "curl -fsSL https://opencode.ai/v2/install | bash" },
          { agent: "codex", version: "codex-cli 0.167.0", latest: "0.167.0", outdated: false, install: "curl -fsSL https://chatgpt.com/codex/install.sh | sh", update: "npm install -g @openai/codex@latest" },
          { agent: "claude", version: null, latest: "2.1.319", outdated: false, install: "curl -fsSL https://claude.ai/install.sh | bash", update: "claude update" },
        ];
        case "agent_launch": {
          const sess = { id: "ag-" + a.agent, serverId: a.id, agent: a.agent, started: new Date().toISOString(), remotePort: 41237, calls: [], client: null, app: "/var/www/app/releases/42", project: "Laravel, Node/Vue, Deployer", git: true, applied: 0 };
          setTimeout(() => { sess.client = a.agent === "codex" ? "codex-mcp-client 0.46.0" : "opencode 2.2.6"; (window.__ev?.["agent-event"] || []).forEach((h) => cbs[h]?.({ event: "agent-event", id: 1, payload: { type: "connected", session: sess.id, client: sess.client } })); }, 200);
          window.__agents = (window.__agents || []).concat([sess]);
          const emit = (payload) => (window.__ev?.["agent-event"] || []).forEach((h) => cbs[h]?.({ event: "agent-event", id: 1, payload }));
          const at = () => new Date().toISOString();
          const calls = [
            { tool: "resources", resource: null, detail: "", rows: 4, ms: 3 },
            { tool: "laravel_failed_jobs", resource: "Demo MySQL", detail: "", rows: 3, ms: 41 },
            { tool: "db_query", resource: "Demo MySQL", detail: "SELECT id, stato, updated_at FROM ordini WHERE codice = 'ORD-2026-1182'", rows: 1, ms: 18 },
            { tool: "db_query", resource: "Demo MySQL", detail: "UPDATE ordini SET stato = 'evaso' WHERE id = 1182", rows: null, ms: 1, error: "sono ammesse solo query di lettura (SELECT, WITH, SHOW, DESCRIBE, EXPLAIN): «UPDATE» non lo è. Le modifiche non si fanno da qui." },
            { tool: "mqtt_retained", resource: "Broker MQTT", detail: "fabbrica/M2/#", rows: 6, ms: 2010 },
          ];
          calls.forEach((c, i) => setTimeout(() => { const call = { at: at(), error: null, ...c }; sess.calls.push(call); emit({ type: "call", session: sess.id, call }); }, 300 + i * 150));
          if (a.agent === "opencode" && window.__proposalKind === "file") setTimeout(() => {
            const proposal = {
              id: "pf1", session: sess.id, serverId: a.id, serverName: "demo produzione", production: true, agent: a.agent, resource: "File dell'app", resourceId: a.id, dbKind: null, kind: "file",
              reason: "Il job SyncSpedizioni fallisce con «cURL error 28: Operation timed out after 10000 milliseconds» (3 job falliti da ieri): il corriere risponde in 12-15 secondi nelle ore di punta. Alzo il timeout a 30 secondi e aggiungo due tentativi con attesa, così un rallentamento non lascia gli ordini in lavorazione.",
              schema: "/var/www/app/releases/42", db: null, created: new Date().toISOString(),
              items: [{ text: "app/Jobs/SyncSpedizioni.php", count: null, note: null, before: {
                isNew: false, abs: "/var/www/app/releases/42/app/Jobs/SyncSpedizioni.php",
                old: "<?php\n\nnamespace App\\Jobs;\n\nuse App\\Models\\Ordine;\nuse Illuminate\\Support\\Facades\\Http;\n\nclass SyncSpedizioni extends Job\n{\n    public $tries = 1;\n\n    public function handle(): void\n    {\n        $ordine = Ordine::findOrFail($this->ordineId);\n        $r = Http::timeout(10)\n            ->get(config('corriere.url') . '/tracking/' . $ordine->ddt);\n        $ordine->aggiornaSpedizione($r->json());\n    }\n}\n",
                new: "<?php\n\nnamespace App\\Jobs;\n\nuse App\\Models\\Ordine;\nuse Illuminate\\Support\\Facades\\Http;\n\nclass SyncSpedizioni extends Job\n{\n    public $tries = 3;\n\n    public $backoff = [60, 300];\n\n    public function handle(): void\n    {\n        $ordine = Ordine::findOrFail($this->ordineId);\n        $r = Http::timeout(30)\n            ->retry(2, 2000)\n            ->get(config('corriere.url') . '/tracking/' . $ordine->ddt);\n        $ordine->aggiornaSpedizione($r->json());\n    }\n}\n",
              } }],
            };
            window.__pending = [proposal];
            emit({ type: "proposal", proposal });
          }, 300 + calls.length * 150 + 200);
          else if (a.agent === "opencode") setTimeout(() => {
            const proposal = {
              id: "pr1", session: sess.id, serverId: a.id, serverName: "demo produzione", production: true, agent: a.agent, resource: "Demo MySQL", resourceId: "m1", dbKind: "mysql", kind: "sql",
              reason: "L'ordine ORD-2026-1182 è stato spedito ieri (c'è la bolla DDT-5531 in documenti_trasporto), ma il job SyncSpedizioni è fallito per un timeout verso il corriere e lo stato è rimasto «in_lavorazione». Lo porto a «spedito» con la data della bolla; il job si può poi rilanciare per allineare il tracking.",
              schema: null, db: null, created: new Date().toISOString(),
              items: [{ text: "UPDATE ordini SET stato = 'spedito', spedito_il = '2026-11-08 16:42:00' WHERE id = 1182", count: 1, note: null, before: { columns: ["id", "codice", "stato", "spedito_il", "updated_at"], rows: [["1182", "ORD-2026-1182", "in_lavorazione", null, "2026-11-08 09:13:22"]], truncated: false } }],
            };
            window.__pending = [proposal];
            emit({ type: "proposal", proposal });
          }, 300 + calls.length * 150 + 200);
          return { id: sess.id, command: `cd '/var/www/app' && CONNECTOR_MCP_TOKEN="$(cat "$HOME/.cache/connector/agent-1a2b3c4d.token")" ${a.agent === "codex" ? "codex -c 'mcp_servers.connector.url=\"http://127.0.0.1:41237/mcp\"' -c 'mcp_servers.connector.bearer_token_env_var=\"CONNECTOR_MCP_TOKEN\"'" : 'OPENCODE_CONFIG_CONTENT="$(cat "$HOME/.cache/connector/agent-1a2b3c4d.json")" opencode --standalone'}`, remotePort: 41237 };
        }
        case "investigation_default_guide": return "1. Capisci la segnalazione: cosa vede il cliente, quando, su quale ordine o macchina.\n2. Log dell'app: storage/logs/, intorno all'orario indicato.\n3. Dati, con gli strumenti di Skipper.\n4. Codice: dal punto dell'errore alla causa.\n5. Le correzioni si propongono (propose_sql, propose_redis, propose_file).\n6. Alla fine: causa, prove, correzione e una bozza di risposta al cliente.";
        case "investigation_mask": return a.text.replace(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/g, (m) => m[0] + "•••@" + m.split("@")[1][0] + "•••." + m.split(".").pop()).replace(/\b3\d{2}[\s.-]?\d{3,4}[\s.-]?\d{3,4}\b/g, (m) => "••• ••" + m.slice(-2));
        case "gmail_threads": return window.__gmail ? [{ id: a.query.startsWith("{") ? `${window.__gmail.id}-seguito` : window.__gmail.id, subject: window.__gmail.subject, from: "Luca", date: new Date().toISOString(), snippet: "", messages: 1 }] : [];
        case "gmail_thread": window.__threadMore = a.more; return window.__gmail;
        case "mail_clean_settings": return { enabled: true, model: "haiku" };
        case "mail_clean_save_settings": return null;
        case "mail_clean": await new Promise((r) => setTimeout(r, 300)); return window.__mailClean || { text: null, discard: a.images.map(() => null), signatures: 0 };
        case "helpdesk_settings": return window.__hdSettings || { enabled: true, address: "helpdesk@example.com", model: "haiku" };
        case "helpdesk_save_settings": window.__hdSettings = a.settings; return null;
        case "helpdesk_check": return null;
        case "helpdesk_list": return (window.__hd || []).map((r) => ({ ...r }));
        case "helpdesk_history": return [...(window.__hd || []), ...(a.old ? window.__hdOld || [] : [])].map((r) => ({ ...r }));
        case "helpdesk_update": {
          const r = (window.__hd || []).find((x) => x.id === a.id);
          if (!r) throw { kind: "other", message: "richiesta inesistente" };
          if ((a.action === "take" || a.action === "link") && r.status === "presa" && r.takenBy !== "io") throw { kind: "other", message: `già presa da ${r.takenBy} alle 10:42` };
          if (a.action === "take" || a.action === "link") Object.assign(r, { status: "presa", takenBy: "io", takenAt: new Date().toISOString(), support: true }, a.action === "link" ? { investigation: a.investigation } : {});
          if (a.action === "release") Object.assign(r, { status: "attesa", takenBy: "", takenAt: "" });
          if (a.action === "dismiss") Object.assign(r, { status: "scartata", dismissedBy: "io" });
          if (a.action === "restore") Object.assign(r, { status: "attesa", support: true, dismissedBy: "" });
          if (a.action === "merge") {
            const t = window.__hd.find((x) => x.id === a.into);
            t.followups = [...(t.followups || []), r.messageId, ...(r.followups || [])];
            t.messages = 1 + t.followups.length;
            Object.assign(r, { status: "unita", mergedInto: t.id });
            return { ...t };
          }
          return { ...r };
        }
        case "investigation_list": return window.__inv || [];
        case "investigation_get": return (window.__inv || [])[0];
        case "investigation_images": return [];
        case "investigation_save": { const inv = { id: "inv1", serverName: "demo produzione", created: new Date().toISOString(), status: "aperta", outcome: "", events: [], ...(window.__inv || []).find((i) => i.id === a.input.id), ...Object.fromEntries(Object.entries(a.input).filter(([, v]) => v != null)), title: a.input.title || a.input.sentText.split("\n")[0], images: (a.input.images || []).map((i) => ({ name: i.name, mime: i.mime, size: 1 })) }; window.__inv = [inv]; return inv; }
        case "investigation_launch": window.__agents = (window.__agents || []).concat([{ id: "ag-opencode", serverId: "srvA", agent: "opencode", started: new Date().toISOString(), remotePort: 41237, calls: [], client: "opencode 2.2.6", app: "/var/www/app", project: "Laravel", git: true, applied: 0 }]); return { id: "ag-opencode", command: `cd '/var/www/app' && CONNECTOR_MCP_TOKEN="$(cat "$HOME/.cache/connector/agent-1a2b3c4d.token")" OPENCODE_CONFIG_CONTENT="$(cat "$HOME/.cache/connector/agent-1a2b3c4d.json")" opencode --standalone`, remotePort: 41237, firstMessage: "Leggi /home/deploy/.cache/connector/agent-1a2b3c4d-indagine/BRIEF.md e segui le istruzioni: è la segnalazione di un cliente da indagare, con 1 screenshot da guardare." };
        case "agent_pending": return window.__pending || [];
        case "agent_changes": return a.session === "ag-codex" ? [
          { path: "/var/www/app/releases/42/app/Jobs/SyncSpedizioni.php", rel: "app/Jobs/SyncSpedizioni.php", origin: "connector", isNew: false, note: null, revertable: true,
            before: "<?php\n\nclass SyncSpedizioni extends Job\n{\n    public $tries = 1;\n\n    public function handle(): void\n    {\n        $r = Http::timeout(10)\n            ->get($url);\n    }\n}\n",
            after: "<?php\n\nclass SyncSpedizioni extends Job\n{\n    public $tries = 3;\n\n    public $backoff = [60, 300];\n\n    public function handle(): void\n    {\n        $r = Http::timeout(30)\n            ->retry(2, 2000)\n            ->get($url);\n    }\n}\n" },
          { path: "/var/www/app/releases/42/resources/js/components/StatoOrdine.vue", rel: "resources/js/components/StatoOrdine.vue", origin: "outside", isNew: false, note: null, revertable: true,
            before: "<template>\n  <span :class=\"classe\">{{ stato }}</span>\n</template>\n",
            after: "<template>\n  <span :class=\"classe\" :title=\"aggiornato\">{{ etichetta }}</span>\n</template>\n" },
        ] : [];
        case "agent_revert": return "ripristinato dall'ultimo commit";
        case "agent_decide": {
          window.__decided = a; window.__pending = [];
          const agentEv = (payload) => (window.__ev?.["agent-event"] || []).forEach((h) => cbs[h]?.({ event: "agent-event", id: 1, payload }));
          agentEv({ type: "proposalClosed", id: a.id });
          if (a.id === "acc-1") window.__chatAfterAccess?.(a.decision?.approve);
          return null;
        }
        // Assistente's chat: a scripted answer with tools, an access request and an action.
        // A Channel takes its messages in order of index: one count per chat, across its turns.
        case "chat_start": { window.__chatCh = a.channel.id ?? Number(String(a.channel).replace("__CHANNEL__:", "")); window.__chatIdx = 0; return "chat-1"; }
        case "chat_end": (window.__chatEnded ??= []).push(a.id); return null;
        case "chat_stop": return null;
        case "chat_revoke": return [];
        case "chat_send": {
          window.__chatSent = [...(window.__chatSent || []), a];
          const send = (m) => cbs[window.__chatCh]?.({ index: window.__chatIdx++, message: m });
          const agentEv = (payload) => (window.__ev?.["agent-event"] || []).forEach((h) => cbs[h]?.({ event: "agent-event", id: 1, payload }));
          const later = (ms, f) => setTimeout(f, ms);
          const say = (text, at) => text.match(/[\s\S]{1,30}/g).forEach((t, i) => later(at + i * 40, () => send({ event: "delta", text: t })));
          // A personal dashboard's chat (its messages name it): a box added, the dashboard told with `board-open`.
          // «Riassumi e ricomincia»: a short summary, then the end of the turn.
          if (a.text.startsWith("Scrivi un riassunto")) {
            say("Riassunto: nella dashboard Vendite sono stati aggiunti due box dei task.", 50);
            later(800, () => send({ event: "turnDone", costUsd: null, ms: 10 }));
            return null;
          }
          const dash = /Dashboard «[^»]*» \(id ([^)]+)\)/.exec(a.text);
          if (dash) {
            later(100, () => send({ event: "tool", id: "d1", name: "dashboard_add_box", summary: "Nuovo box" }));
            say("Sto preparando il box…", 150);
            later(1200, () => {
              (window.__mcpSaved ??= []).push({ id: `n${window.__mcpSaved.length + 1}`, serverId: "", board: dash[1], title: "Box dalla chat", tool: "my_tasks", values: {}, view: "kpi", w: 1, h: 1, refreshMin: 0, recipe: { calls: [{ server: "m1", tool: "my_tasks" }], render: "kpi", transform: "return [{ label: 'Task', value: results[0].tasks.length }]" } });
              send({ event: "toolDone", id: "d1", error: false });
              agentEv({ type: "assistant", chat: "chat-1", action: { kind: "board-open", board: dash[1] } });
            });
            later(1400, () => send({ event: "turnDone" }));
            return null;
          }
          later(100, () => send({ event: "tool", id: "t1", name: "servers", summary: "" }));
          later(300, () => send({ event: "toolDone", id: "t1", error: false }));
          later(400, () => send({ event: "tool", id: "t2", name: "request_access", summary: "su cliente C · per contare i job falliti" }));
          later(600, () => agentEv({ type: "proposal", proposal: { id: "acc-1", session: "chat-chat-1", serverId: "srvC", serverName: "cliente C", production: false, agent: "Assistente (chat)", resource: "cliente C", resourceId: "srvC", dbKind: null, kind: "access", reason: "Per contare i job falliti delle ultime 24 ore anche su cliente C, dove l'accesso degli agenti è spento.", schema: null, db: null, items: [], created: new Date().toISOString() } }));
          window.__chatAfterAccess = (ok) => {
            send({ event: "toolDone", id: "t2", error: false });
            if (ok) agentEv({ type: "assistant", chat: "chat-1", action: { kind: "access", servers: ["srvC"] } });
            later(100, () => send({ event: "tool", id: "t3", name: "laravel_failed_jobs", summary: "su demo produzione · «Demo MySQL»" }));
            later(400, () => send({ event: "toolDone", id: "t3", error: false }));
            later(450, () => send({ event: "tool", id: "t4", name: "open_query", summary: "su demo produzione · «Demo MySQL» · SELECT queue, COUNT(*) FROM failed_jobs…" }));
            later(500, () => { send({ event: "toolDone", id: "t4", error: false }); agentEv({ type: "assistant", chat: "chat-1", action: { kind: "query", resourceId: "m1", sql: "SELECT queue, COUNT(*) AS falliti\nFROM failed_jobs\nWHERE failed_at >= NOW() - INTERVAL 1 DAY\nGROUP BY queue;" } }); });
            say("Nelle ultime 24 ore:\n\n| Server | Job falliti |\n|---|---|\n| demo produzione | **3** (coda `default`) |\n| cliente C | 0 |\n\nTutti e tre per `SyncOrders`: timeout verso il gestionale. Ti ho aperto la query per vederli per coda (non eseguita).", 600);
            later(3000, () => send({ event: "turnDone", costUsd: 0.02, ms: 4200 }));
          };
          return null;
        }
        case "agent_list": return JSON.parse(JSON.stringify((window.__agents || []).filter((x) => !a.id || x.serverId === a.id)));
        case "agent_stop": { window.__agents = (window.__agents || []).filter((x) => x.id !== a.session); (window.__ev?.["agent-event"] || []).forEach((h) => cbs[h]?.({ event: "agent-event", id: 1, payload: { type: "ended", session: a.session, reason: "interrotto da Skipper" } })); return null; }
        case "quick_list": return window.__quick || [{ id: "q1", connId: null, name: "Spazio su disco", command: "df -h" }, { id: "q2", connId: "m1", name: "Log Laravel", command: "tail -f {app}/storage/logs/laravel.log" }];
        case "quick_upsert": { const q = { ...a.command, id: a.command.id || "q" + Date.now() }; window.__quick = [...(window.__quick || []).filter((x) => x.id !== q.id), q]; return q; }
        case "quick_delete": window.__quick = (window.__quick || []).filter((x) => x.id !== a.id); return null;
        case "fs_stat": { const t = (window.__files || {})[a.path]; const nm = a.path.split("/").pop(); if (t === undefined && /^(note|nuovo)/.test(nm)) return null; return { name: a.path.split("/").pop(), path: a.path, dir: false, link: false, size: t !== undefined ? t.length : ((window.__sizes || {})[a.path] ?? 100), modified: 1762430000 + (window.__mtime || 0), mode: 0o644, owner: "deploy", group: "deploy" }; }
        case "fs_write_text": {
          window.__files = { ...(window.__files || {}), [a.path]: a.text };
          if (a.previous !== undefined && a.previous !== a.text) window.__hist = [{ id: (window.__hist || []).length + 1, path: a.path, savedAt: new Date().toISOString(), size: a.previous.length, content: a.previous }, ...(window.__hist || [])];
          return null;
        }
        case "fs_history_list": return (window.__hist || []).filter((h) => h.path === a.path).map(({ id, savedAt, size }) => ({ id, savedAt, size }));
        case "fs_history_read": return (window.__hist || []).find((h) => h.id === a.id)?.content ?? "";
        case "fs_history_clear": { const n = (window.__hist || []).length; window.__hist = []; return n; }
        case "fs_read_bytes": return "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAKklEQVR4nGNgGAWjYBSMglEwCkbBKBgFo2AUjIJRMApGwSgYBaNgFIwCAgBgEAAB1y6z1QAAAABJRU5ErkJggg==";
        case "fs_php_lint": return /Route::get\('\/', function \(\) \{ return/.test(a.text) && a.text.includes("BUG") ? { ok: false, unavailable: false, line: 5, message: 'Parse error: syntax error, unexpected identifier "BUG" on line 5' } : { ok: true, unavailable: false, line: null, message: "nessun errore di sintassi" };
        case "fs_upload_start": case "fs_download_start": {
          const id = a.channel.id; const send = (m, i) => cbs[id]?.({ index: i, message: m });
          setTimeout(() => send({ event: "progress", bytes: 3_000_000, rows: 1, total: 10_000_000, elapsedMs: 800, message: null }, 0), 50);
          // Downloads for a drag to the Finder complete quickly.
          if (a.request.localDir?.includes("connector-drag")) setTimeout(() => send({ event: "done", bytes: 10_000_000, rows: 1, elapsedMs: 900, path: null, warnings: "" }, 1), 300);
          return null;
        }
        case "fs_drag_dir": return "/var/folders/xy/T/connector-drag/4f2a";
        case "plugin:drag|start_drag": window.__dragged = a.item; return null;
        case "texts_list": { try { return JSON.parse(localStorage.getItem("__mockTexts") || "[]"); } catch { return []; } }
        case "texts_save": { const all = JSON.parse(localStorage.getItem("__mockTexts") || "[]").filter((b) => b.id !== a.id); all.splice(a.ord, 0, a.data); localStorage.setItem("__mockTexts", JSON.stringify(all)); return null; }
        case "texts_delete": {
          const all = JSON.parse(localStorage.getItem("__mockTexts") || "[]");
          const b = all.find((x) => x.id === a.id);
          // As store.rs: an untitled text or unsaved changes go to the trash.
          if (b?.text?.trim() && (!b.path || b.text !== b.saved)) mockVersion("text", b.id, b.path ? b.name : b.text.trim().split("\n")[0], b.text, "deleted", { path: b.path, name: b.name, lang: b.lang });
          localStorage.setItem("__mockTexts", JSON.stringify(all.filter((x) => x.id !== a.id)));
          return null;
        }
        case "texts_opened": return [];
        // Who has Testi: shared by the pages like the backend (localStorage), told to this page by event.
        case "texts_owner": return localStorage.getItem("__mockTextsOwner");
        case "texts_claim": {
          localStorage.setItem("__mockTextsOwner", winLabel);
          setTimeout(() => (window.__ev?.["texts:owner"] || []).forEach((h) => cbs[h]?.({ event: "texts:owner", id: 1, payload: { owner: winLabel } })), 0);
          return null;
        }
        case "texts_released": return null;
        case "procedure_list": return [{ id: "app-utente-nuovo", source: "repo", folder: "app-v6", title: "Nuovo utente app", description: "", version: "2.0.0", tags: [], steps: 2, multiServer: false, error: null, changed: false }, ...Object.values(window.__drafts || {}).map((d) => ({ id: d.procedure.id, source: "draft", folder: "", title: d.procedure.title, description: "", version: "1.0.0", tags: [], steps: 1, multiServer: true, error: null, changed: false }))];
        case "procedure_draft_from_command": {
          const id = a.title.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "procedura";
          const names = [...new Set([...a.command.matchAll(/\{\{\s*([A-Za-z_]\w*)\s*\}\}/g)].map((m) => m[1]))];
          const procedure = { format: 2, id, version: "1.0.0", title: a.title, params: names.map((n) => ({ name: n, required: true })), steps: [{ title: a.title, kind: "command", command: a.command, timeout_secs: a.timeoutSecs }] };
          const text = `format = 2\nid = "${id}"\nversion = "1.0.0"\ntitle = "${a.title}"\n${names.map((n) => `\n[[params]]\nname = "${n}"\nrequired = true\n`).join("")}\n[[steps]]\ntitle = "${a.title}"\nkind = "command"\ncommand = ${JSON.stringify(a.command)}\ntimeout_secs = ${a.timeoutSecs}\n`;
          (window.__drafts = window.__drafts || {})[id] = { text, procedure, error: null };
          return id;
        }
        case "procedure_get": return (window.__drafts || {})[a.id] ?? { text: "", procedure: null, error: "non trovata" };
        case "procedure_validate": return { text: a.text, procedure: null, error: null };
        case "procedure_repo_status": case "procedure_repo_sync": return { cloned: true, dir: "/tmp/procedure-repo", folder: "/tmp/procedure-repo/procedure", sha: "dc09978", branch: "main", changed: [], ahead: 0, error: null, needsTerminal: false, command: null };
        case "procedure_runs": case "procedure_batches": case "procedure_batch_messages": return [];
        case "mcp_external_status": case "mcp_external_set": case "mcp_external_regenerate": return { enabled: !!a?.settings?.enabled, port: a?.settings?.port ?? 4747, listening: !!a?.settings?.enabled, error: null, url: "http://127.0.0.1:4747/mcp", command: null, calls: 0, servers: 0, plugin: false, context: !!a?.settings?.context, propose: !!a?.settings?.propose, procedures: !!a?.settings?.procedures };
        case "ui_answer": (window.__uiAnswers ||= {})[a.id] = a.value; return true;
        case "mcp_servers_list": return (window.__mcpServers ??= [{ id: "m1", name: "tracker", enabled: true, kind: "http", target: "https://tracker.example/mcp", imported: true, envVars: false, auth: true, defaultPerm: "allow", perms: {} }]);
        case "mcp_server_perm": { const s = window.__mcpServers.find((x) => x.id === a.id); s.perms = { ...s.perms, [a.tool]: a.perm }; return [...window.__mcpServers]; }
        case "mcp_server_perms": { const s = window.__mcpServers.find((x) => x.id === a.id); s.defaultPerm = a.defaultPerm; s.perms = a.perms; return [...window.__mcpServers]; }
        case "mcp_calls_list": return [...(window.__mcpCalls || [])].reverse();
        case "mcp_calls_clear": window.__mcpCalls = []; return 0;
        case "mcp_tools": return [{ name: "my_tasks", title: "I miei task", description: "I task assegnati a me", inputSchema: { type: "object", properties: { status: { type: "string", enum: ["open", "in_progress"] } } }, annotations: { readOnlyHint: true } }, { name: "log_hours", description: "Registra ore", inputSchema: { type: "object", properties: { task_id: { type: "integer" }, hours: { type: "number" } }, required: ["task_id", "hours"] } }];
        case "mcp_call": (window.__mcpCalls ??= []).push({ id: window.__mcpCalls.length + 1, at: new Date().toISOString(), serverId: a.id, serverName: "tracker", tool: a.tool, origin: a.origin || "strumenti", args: JSON.stringify(a.args), ok: true, error: null, ms: 12, preview: null }); return a.tool === "log_hours" ? { isError: false, structured: null, ms: 9, text: "Ore registrate." } : { isError: false, structured: null, ms: 12, text: JSON.stringify({ tasks: [{ id: 41, name: "Carrello lento", priority: "alta", status: "in_progress", ore: 12.5, scadenza: "2026-11-27", link: "https://tracker.example/task/41" }, { id: 42, name: "Menu mobile", priority: "media", status: "open", ore: 3, scadenza: "2026-12-04", link: "https://tracker.example/task/42" }, { id: 43, name: "Backup notturno", priority: "bassa", status: "done", ore: 1250, scadenza: "2026-11-20", link: "https://tracker.example/task/43" }] }) };
        case "mcp_saved_list": return (window.__mcpSaved ??= [{ id: "b1", serverId: "m1", title: "Task in corso", tool: "my_tasks", values: { status: "in_progress" }, view: "auto", w: 2, h: 2, refreshMin: 0, actions: [{ label: "+1h", tool: "log_hours", args: { task_id: "{{id}}", hours: "1" } }] }, { id: "b2", serverId: "m1", title: "Task per priorità", tool: "my_tasks", values: {}, view: "list", w: 2, h: 3, refreshMin: 0, recipe: { calls: [{ tool: "my_tasks", args: { since: "{{lunedi}}" } }], render: "list", transform: "return results[0].tasks.map(t => ({ title: t.name, subtitle: 'priorità ' + t.priority, badge: t.status }))" } }, { id: "b3", serverId: "m1", title: "Oggi", tool: "my_tasks", values: {}, view: "kpi", w: 3, h: 1, refreshMin: 0, recipe: { calls: [{ tool: "my_tasks" }], render: "kpi", transform: "return [{ label: 'Ore lavorate', value: 6.5, format: 'hours', target: 8 }, { label: 'Task aperti', value: results[0].tasks.filter(t => t.status !== 'done').length, delta: -12, deltaGood: 'down', trend: [5, 4, 6, 3, 2] }, { label: 'Fatturato', value: 12345.5, format: 'euro', tone: 'green' }]" } }, { id: "b4", serverId: "m1", title: "Ore per stato", tool: "my_tasks", values: {}, view: "donut", w: 1, h: 2, refreshMin: 0, recipe: { calls: [{ tool: "my_tasks" }], render: "donut", transform: "return { format: 'hours', items: results[0].tasks.map(t => ({ label: t.status, value: t.ore / 10 })) }" } }, { id: "b5", serverId: "m1", title: "Ore per task", tool: "my_tasks", values: {}, view: "bar", w: 1, h: 2, refreshMin: 0, recipe: { calls: [{ tool: "my_tasks" }], render: "bar", transform: "return { format: 'hours', items: results[0].tasks.map(t => ({ label: t.name + ' (progetto lungo)', value: t.ore / 10 })) }" } }, { id: "b6", serverId: "m1", title: "Stima", tool: "my_tasks", values: {}, view: "progress", w: 1, h: 2, refreshMin: 0, recipe: { calls: [{ tool: "my_tasks" }], render: "progress", transform: "return results[0].tasks.map(t => ({ label: t.name, value: t.ore / 10, max: 8, format: 'hours' }))" } }, { id: "b7", serverId: "m1", title: "La giornata", tool: "my_tasks", values: {}, view: "timeline", w: 3, h: 1, refreshMin: 0, recipe: { calls: [{ tool: "my_tasks" }], render: "timeline", transform: "return { items: [{ label: 'Carrello lento', group: 'shop', start: '09:05', end: '11:10' }, { label: 'Menu mobile', group: 'sito', start: '11:30', end: '12:45' }, { label: 'Carrello lento', group: 'shop', start: '14:20', end: '16:00' }] }" } }, { id: "v1b1", serverId: "", board: "v1", title: "Ordini di oggi", tool: "api:r1", values: {}, view: "table", w: 3, h: 2, refreshMin: 0, recipe: { calls: [{ server: "m1", tool: "my_tasks" }, { api: { request: "r1", query: { dal: "{{oggi}}" } } }], render: "table", transform: "return results[1].ordini.map(o => ({ ...o, task_aperti: results[0].tasks.filter(t => t.status !== 'done').length }))" }, alert: { text: "Avvisa se gli ordini di oggi sono meno di 5", check: "if (value.length < 5) return `Solo ${value.length} ordini oggi`", everyMin: 15, enabled: true } }, { id: "v1b4", serverId: "", board: "v1", title: "Periodo scelto", tool: "my_tasks", values: {}, view: "kpi", w: 1, h: 1, refreshMin: 0, recipe: { calls: [{ server: "m1", tool: "my_tasks", args: { since: "{{var.periodo}}" } }], render: "kpi", transform: "return [{ label: 'Periodo', value: vars.periodo }]" } }, { id: "v1b2", serverId: "", board: "v1", title: "Monitor dei siti", tool: "my_tasks", values: {}, view: "status", w: 2, h: 2, refreshMin: 0, recipe: { calls: [{ server: "m1", tool: "my_tasks" }], render: "status", transform: "return [['Shop', 'UP', '120 ms', 'Vendite'], ['Checkout', 'DOWN', '—', 'Vendite'], ['Catalogo', 'UP', '95 ms', 'Vendite'], ['Sito', 'UP', '210 ms', 'Marketing'], ['Blog', 'UP', '340 ms', 'Marketing'], ['Newsletter', 'warning', '1,2 s', 'Marketing']].map(([label, status, value, group]) => ({ label, status, value, group }))" } }, { id: "v1b3", serverId: "", board: "v1", title: "Uptime per sito", tool: "my_tasks", values: {}, view: "table", w: 1, h: 2, refreshMin: 0, table: { colors: { uptime: [{ op: "<", value: 98, tone: "red" }, { op: "<", value: 99.5, tone: "amber" }, { op: ">=", value: 99.5, tone: "green" }] } }, recipe: { calls: [{ server: "m1", tool: "my_tasks" }], render: "table", transform: "return [['Shop', 'Vendite', '99.98%'], ['Checkout', 'Vendite', '97.2%'], ['Catalogo', 'Vendite', '99.3%'], ['Sito', 'Marketing', '100%'], ['Blog', 'Marketing', '99.9%']].map(([sito, gruppo, uptime]) => ({ sito, gruppo, uptime }))" } }]);
        case "mcp_saved_save": {
          if (window.__saveDelay) await new Promise((r) => setTimeout(r, window.__saveDelay)); const all = (window.__mcpSaved ??= []); const c = { ...a.call, id: a.call.id || `b${all.length + 1}` }; const i = all.findIndex((x) => x.id === c.id); if (i >= 0) all[i] = c; else all.push(c); return [...all]; }
        case "mcp_saved_delete": { const old = (window.__mcpSaved || []).find((x) => x.id === a.id); if (old?.board) (window.__removed ??= []).unshift({ at: Date.now(), by: "utente", note: "", call: old }); return (window.__mcpSaved = (window.__mcpSaved || []).filter((x) => x.id !== a.id)); }
        // Earlier versions and removed boxes (src-tauri/src/mcp/box_versions.rs).
        case "box_versions": return (window.__versions ??= { v1b3: [{ at: Date.now() - 3600_000, by: "chat", note: "titolo", call: { ...(window.__mcpSaved ?? []).find((x) => x.id === "v1b3"), title: "Uptime (prima)" } }] })[a.id] ?? [];
        case "box_restore": { const list = window.__versions?.[a.id] ?? []; const v = list.find((x) => x.at === a.at); const all = window.__mcpSaved; const i = all.findIndex((x) => x.id === a.id); window.__versions[a.id] = [{ at: Date.now(), by: "utente", note: "prima del ripristino", call: all[i] }, ...list.filter((x) => x !== v)]; all[i] = { ...v.call, board: all[i].board }; return [...all]; }
        case "board_removed": return (window.__removed ?? []).filter((x) => x.call.board === a.board);
        case "box_restore_removed": { const v = (window.__removed ?? []).find((x) => x.call.id === a.id); window.__removed = window.__removed.filter((x) => x !== v); window.__mcpSaved.push(v.call); return [...window.__mcpSaved]; }
        case "mcp_saved_reorder": { const all = window.__mcpSaved || []; const pick = a.ids.map((id) => all.find((c) => c.id === id)).filter(Boolean); return (window.__mcpSaved = [...pick, ...all.filter((c) => !a.ids.includes(c.id))]); }
        // Personal dashboards (Dashboard → pills): one with a box mixing an MCP server and an API GET.
        case "boards_list": return [...(window.__boards ??= [{ id: "v1", name: "Vendite", vars: [{ name: "periodo", label: "Periodo", options: [{ value: "oggi", label: "Oggi" }, { value: "settimana", label: "Settimana" }], default: "oggi" }] }])];
        case "board_set_vars": { const b = window.__boards.find((x) => x.id === a.id); b.vars = a.vars; return b; }
        case "board_create": { const b = { id: `v${(window.__boards ??= []).length + 2}`, name: a.name.trim() }; window.__boards.push(b); return b; }
        case "board_rename": return (window.__boards = (window.__boards ?? []).map((b) => (b.id === a.id ? { ...b, name: a.name.trim() } : b)));
        case "board_delete": window.__mcpSaved = (window.__mcpSaved ?? []).filter((c) => c.board !== a.id); return (window.__boards = (window.__boards ?? []).filter((b) => b.id !== a.id));
        case "board_reorder": return window.__boards ?? [];
        case "board_export": window.__exported = { id: a.id, path: a.path }; return null;
        case "board_import": { const b = { id: `v${window.__boards.length + 2}`, name: "Vendite (importata)" }; window.__boards.push(b); window.__mcpSaved.push({ id: "imp1", serverId: "", board: b.id, title: "Ordini importati", tool: "my_tasks", values: {}, view: "kpi", w: 1, h: 1, refreshMin: 0, recipe: { calls: [{ server: "m1", tool: "my_tasks" }], render: "kpi", transform: "return [{ label: 'Task', value: results[0].tasks.length }]" } }); return { board: b, imported: 1, skipped: [{ title: "Ticket", why: "server MCP «Jira» inesistente" }], alerts: 0 }; }
        case "board_duplicate": { const src = window.__boards.find((b) => b.id === a.id); const b = { id: `v${window.__boards.length + 2}`, name: `${src.name} (copia)` }; window.__boards.push(b); for (const c of window.__mcpSaved.filter((x) => x.board === a.id)) window.__mcpSaved.push({ ...c, id: `${c.id}c`, board: b.id, alert: c.alert && { ...c.alert, enabled: false } }); return b; }
        case "board_api_call": if (window.__apiFail) throw { kind: "other", message: "il portale non risponde (HTTP 503)" }; return { ordini: [{ numero: "A-101", cliente: "Rossi srl", totale: 1250.5, stato: "spedito" }, { numero: "A-102", cliente: "Bianchi spa", totale: 830, stato: "in attesa" }] };
        // The alert of the «Ordini di oggi» box holds (red dot on the pill, strip on the box).
        case "board_alerts_state": return { ...(window.__alerts ??= { v1b1: { active: true, message: "Solo 2 ordini oggi", since: 1764000000, lastRun: 1764000600, lastError: null, failures: 0, board: "v1" } }) };
        case "board_alert_check": return (window.__alerts ??= {})[a.boxId] ?? { active: false, message: "", since: 0, lastRun: 0, lastError: null, failures: 0, board: "v1" };
        case "api_env_secret_bind": return null;
        case "api_oauth_status": return { configured: true, connected: false, hasClientSecret: false, host: "" };
        case "api_oauth_connect": return { configured: true, connected: true, hasClientSecret: true, host: a.host ?? "" };
        case "api_oauth_disconnect": return { configured: true, connected: false, hasClientSecret: false, host: "" };
        case "worklog_settings_get": return { schedule: { days: [1, 2, 3, 4, 5], slots: [["09:00", "13:00"], ["14:00", "18:00"]], gapMin: 15, tailMin: 5, maxDayMin: 480, roundMin: 15 }, sources: ["local"], mappings: {} };
        case "worklog_settings_set": return null;
        case "ai_memory_get": return window.__aiMemory ?? { general: "- Rispondi in modo breve", servers: {} };
        case "ai_memory_set": window.__aiMemory = a.memory; return null;
        // Notizie: two categories with invented outlets and headlines.
        case "news_overview": {
          const n = (window.__news ??= mockNews());
          const unread = {};
          for (const i of n.items) if (!i.read && i.relevance !== 0) unread[i.categoryId] = (unread[i.categoryId] ?? 0) + 1;
          return { categories: n.cats, unread, fresh: n.items.filter((i) => i.fresh && !i.read).length };
        }
        case "news_seen": {
          const n = (window.__news ??= mockNews());
          for (const i of n.items) i.fresh = false;
          newsChanged();
          return null;
        }
        case "news_settings_get": return (window.__newsSettings ??= { background: true, morning: { enabled: false, time: "08:00", weekdaysOnly: true, categories: [] }, ai: { enabled: true, model: "sonnet", mask: true }, clean: "button" });
        case "news_settings_set": window.__newsSettings = a.settings; return a.settings;
        case "news_ai_prefs": window.__newsAiPrefs = a.prefs; return null;
        case "news_digest_context": {
          const n = (window.__news ??= mockNews());
          const cat = n.cats.find((c) => c.id === a.category);
          const list = n.items.filter((i) => i.categoryId === a.category && Date.parse(i.published) >= Date.now() - a.hours * 3600_000);
          const text = [`Categoria: ${cat.name}`, `Periodo: ultime ${a.hours} ore`, `Cosa interessa all'utente: ${cat.interests || "non indicato"}`, `Notizie (${list.length}):`, ...list.map((i) => `- [${i.source}] ${i.title} — ${i.summary} <${i.url}>`)].join("\n");
          return { text, count: list.length };
        }
        case "news_rank": {
          // As Claude would: the banks first, crypto out.
          const n = (window.__news ??= mockNews());
          let k = 0;
          for (const i of n.items.filter((x) => x.categoryId === a.category && x.relevance == null)) {
            i.relevance = /banch|FTSE/i.test(i.title) ? 3 : /crypto|cripto/i.test(i.title) ? 0 : /gas|tass/i.test(i.title) ? 2 : 1;
            k++;
          }
          window.__newsRanked = (window.__newsRanked ?? 0) + 1;
          return k;
        }
        case "news_catalog": return mockNewsCatalog();
        case "news_category_add_catalog": {
          const n = (window.__news ??= mockNews());
          const c = mockNewsCatalog().find((x) => x.id === a.catalogId);
          if (n.cats.some((x) => x.catalogId === c.id)) throw { kind: "other", message: `«${c.name}» è già tra le tue categorie` };
          const cat = { id: "c-" + c.id, name: c.name, interests: "", catalogId: c.id, feeds: c.feeds.map((f, i) => ({ ...f, id: `f-${c.id}-${i}`, enabled: true })) };
          n.cats.push(cat);
          return cat;
        }
        case "news_category_save": {
          const n = (window.__news ??= mockNews());
          const cat = { ...a.category, id: a.category.id || "c-" + Math.random().toString(36).slice(2, 8), feeds: a.category.feeds.map((f) => ({ ...f, id: f.id || "f-" + Math.random().toString(36).slice(2, 8) })) };
          n.cats = n.cats.some((x) => x.id === cat.id) ? n.cats.map((x) => (x.id === cat.id ? cat : x)) : [...n.cats, cat];
          return cat;
        }
        case "news_category_delete": { const n = (window.__news ??= mockNews()); n.cats = n.cats.filter((c) => c.id !== a.id); n.items = n.items.filter((i) => i.categoryId !== a.id); return null; }
        case "news_categories_reorder": { const n = (window.__news ??= mockNews()); n.cats = a.ids.map((id) => n.cats.find((c) => c.id === id)).filter(Boolean); return null; }
        case "news_feed_test":
          // The address of a site (no «feed» or «rss» in it): its two feeds.
          if (!/feed|rss|atom|xml/i.test(a.url)) return { title: "", count: 0, newest: null, sample: [], candidates: [{ url: "https://www.sito.example/feed/", title: "Il Sito · Tutto", count: 30, newest: new Date().toISOString(), lang: "it" }, { url: "https://www.sito.example/economia/feed/", title: "Il Sito · Economia", count: 12, newest: new Date().toISOString(), lang: "it" }] };
          return { title: "Feed di prova", count: 20, newest: new Date().toISOString(), sample: ["Prima notizia"], candidates: [] };
        case "news_refresh": return { read: 0, newItems: 0, errors: [] };
        case "news_items": {
          const f = a.filter, words = (f.query || "").toLowerCase().split(/\s+/).filter(Boolean);
          window.__newsLastSort = f.sort;
          const back = { today: 0, yesterday: 1, week: 6 }[f.period];
          const midnight = back == null ? 0 : new Date(new Date().setHours(0, 0, 0, 0) - back * 86_400_000).setHours(0, 0, 0, 0);
          const since = Math.max(f.sinceHours ? Date.now() - f.sinceHours * 3600_000 : 0, midnight);
          return (window.__news ??= mockNews()).items
            .filter((i) => (!f.category || i.categoryId === f.category) && (f.show !== "unread" || (!i.read && i.relevance !== 0)) && (f.show !== "saved" || i.saved) && Date.parse(i.published) >= since)
            .filter((i) => words.every((w) => `${i.title} ${i.summary} ${i.source}`.toLowerCase().includes(w)))
            .filter((i) => (f.minRelevance == null || (i.relevance ?? -1) >= f.minRelevance) && (!f.source || i.source === f.source))
            .map((i) => ({ ...i }))
            // As items(): «Per rilevanza» day by day, the score within the day.
            .sort((x, y) => (f.sort === "relevance" ? new Date(y.published).toDateString() !== new Date(x.published).toDateString() ? Date.parse(y.published) - Date.parse(x.published) : (x.relevance == null) - (y.relevance == null) || (y.relevance ?? 0) - (x.relevance ?? 0) : 0) || Date.parse(y.published) - Date.parse(x.published));
        }
        case "news_sources": {
          const n = {};
          for (const i of (window.__news ??= mockNews()).items) if (!a.category || i.categoryId === a.category) n[i.source] = (n[i.source] ?? 0) + 1;
          return Object.entries(n).map(([name, count]) => ({ name, count })).sort((x, y) => y.count - x.count || x.name.localeCompare(y.name));
        }
        case "news_mark": {
          for (const i of (window.__news ??= mockNews()).items) if (a.keys.includes(i.key)) Object.assign(i, a.read == null ? {} : { read: a.read }, a.saved == null ? {} : { saved: a.saved });
          if (a.read != null) newsChanged();
          return null;
        }
        case "news_digests": return ((window.__news ??= mockNews()).digests ?? []).filter((d) => d.categoryId === a.category);
        case "news_digest_save": { const n = (window.__news ??= mockNews()); const d = { id: "d-" + Date.now(), categoryId: a.category, hours: a.hours, items: a.items, text: a.text, createdAt: new Date().toISOString(), auto: false }; n.digests = [d, ...(n.digests ?? [])]; return d; }
        case "news_digest_delete": { const n = (window.__news ??= mockNews()); n.digests = (n.digests ?? []).filter((d) => d.id !== a.id); return null; }
        case "news_article": return {
          url: a.url, title: "Articolo", site: "Mercati Oggi", problem: null, cleaned: (window.__newsCleaned ??= {})[a.url] ?? null,
          text: "Seduta positiva per la Borsa di Milano, che chiude la giornata in rialzo trainata dai titoli bancari dopo i conti del trimestre.\n\nIl caffè dei mercati: ricevi ogni mattina la nostra Newsletter con le notizie della giornata.\n\n### Le banche\n\nI principali istituti hanno guadagnato tra l'1 e il 3 per cento, con volumi superiori alla media delle ultime settimane.\n\n- Le utility hanno perso terreno con il calo del prezzo del gas.\n- Lo spread resta stabile sotto i 120 punti base.\n\n### Le prossime settimane\n\nGli operatori guardano alla riunione della banca centrale di gennaio, che potrebbe aprire a un taglio dei tassi.",
        };
        case "news_article_clean": {
          // As clean.rs: the blocks that are not the article out, the rest word for word.
          await new Promise((r) => setTimeout(r, 400));
          const blocks = a.text.split("\n\n");
          const kept = blocks.filter((b) => !/newsletter/i.test(b));
          return ((window.__newsCleaned ??= {})[a.url] = { text: kept.join("\n\n"), removed: blocks.length - kept.length });
        }
        case "notes_list": return (window.__notes ??= mockNotes()).map((n) => ({ ...n }));
        case "notes_save": {
          const all = (window.__notes ??= mockNotes());
          const prev = all.find((x) => x.id === a.note.id);
          // As versions.rs: the previous text kept (here at every change), `conflict` on an old base.
          const conflict = !!prev && !!a.note.updatedAt && a.note.updatedAt !== prev.updatedAt && prev.body !== a.note.body;
          if (prev && prev.body.trim() && prev.body !== a.note.body) mockVersion("note", prev.id, prev.title || prev.body.split("\n")[0], prev.body, conflict ? "conflict" : "auto", prev);
          const n = { ...a.note, id: a.note.id || "n-" + Math.random().toString(36).slice(2, 8), createdAt: a.note.createdAt || new Date().toISOString(), updatedAt: new Date(Math.max(Date.now(), prev ? Date.parse(prev.updatedAt) + 1 : 0)).toISOString(), doneAt: a.note.done ? (prev?.done && prev.doneAt) || new Date().toISOString() : null };
          window.__notes = [n, ...all.filter((x) => x.id !== n.id)];
          return conflict ? { ...n, conflict: true } : n;
        }
        case "notes_delete": {
          const n = (window.__notes ?? []).find((x) => x.id === a.id);
          if (n) mockVersion("note", n.id, n.title || n.body.split("\n")[0], n.body, "deleted", n);
          window.__notes = (window.__notes ?? []).filter((x) => x.id !== a.id);
          return null;
        }
        case "versions_list": return (window.__noteVersions ?? []).filter((v) => v.kind === a.kind && v.itemId === a.id).map(({ body, ...v }) => v).reverse();
        case "versions_read": { const v = (window.__noteVersions ?? []).find((x) => x.id === a.id); if (!v) throw { kind: "other", message: "versione non trovata" }; return v; }
        case "versions_trash": {
          const live = new Set(a.kind === "note" ? (window.__notes ?? []).map((n) => n.id) : JSON.parse(localStorage.getItem("__mockTexts") || "[]").map((b) => b.id));
          const last = new Map();
          for (const v of window.__noteVersions ?? []) if (v.kind === a.kind) last.set(v.itemId, v);
          return [...last.values()].filter((v) => v.reason === "deleted" && !live.has(v.itemId)).reverse();
        }
        case "versions_delete": {
          const trashed = a.trash ? new Set(window.__noteVersions.filter((v) => v.kind === a.kind && v.reason === "deleted").map((v) => v.itemId)) : null;
          window.__noteVersions = (window.__noteVersions ?? []).filter((v) => !(v.kind === a.kind && (v.id === a.id || v.itemId === a.item || trashed?.has(v.itemId))));
          return null;
        }
        case "versions_keep": return mockVersion(a.kind, a.id, a.title, a.body, "restore", a.meta ?? null);
        case "notes_restore_version": {
          const v = (window.__noteVersions ?? []).find((x) => x.id === a.version);
          const cur = (window.__notes ?? []).find((x) => x.id === v.itemId);
          if (cur) mockVersion("note", cur.id, cur.title, cur.body, "restore", cur);
          const n = { ...(cur ?? v.meta), body: v.body, updatedAt: new Date().toISOString() };
          window.__notes = [n, ...(window.__notes ?? []).filter((x) => x.id !== n.id)];
          return n;
        }
        case "pw_list": case "web_logins": return [];
        case "pw_state": case "pw_lock": case "pw_unlock": return { unlocked: false, secondsLeft: 0 };
        case "plugin:clipboard-manager|write_text": window.__clip = a.text ?? a.data ?? ""; return null;
        case "plugin:clipboard-manager|read_text": return window.__clip ?? "";
        case "set_autocommit": window.__autocommit = a.on; return null;
        case "window_restore": return 0;
        case "window_ids": return ["abc123"];
        default: return null;
      }
    },
  };
})();
