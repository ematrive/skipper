import { AlertTriangle, Dices, Eye, EyeOff, KeyRound, Lock, Pencil, Plus, RefreshCw, Save, Trash2, Unlock, UserPlus, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { errMsg, sqlApi, type ConnectionConfig, type PrivScope, type ResultSet, type RoleAttrs, type UserCaps, type UserOp, type UserPrivileges } from "../../lib/api";
import { confirmDialog, formDialog } from "../../lib/dialog";
import { confirmProd, confirmTyped } from "../../lib/prodConfirm";
import { Modal } from "../../lib/Modal";
import { DataGrid } from "./DataGrid";

// ---------- privilege catalogs (the backend re-checks against its whitelist) ----------

const MY_COMMON = ["SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "DROP", "ALTER", "INDEX", "REFERENCES", "CREATE TEMPORARY TABLES", "LOCK TABLES", "EXECUTE", "CREATE VIEW", "SHOW VIEW", "CREATE ROUTINE", "ALTER ROUTINE", "EVENT", "TRIGGER"];
const MY_GLOBAL = ["RELOAD", "SHUTDOWN", "PROCESS", "FILE", "SHOW DATABASES", "SUPER", "REPLICATION SLAVE", "REPLICATION CLIENT", "CREATE USER", "CREATE ROLE", "DROP ROLE", "CREATE TABLESPACE"];
const MY_TABLE = ["SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "DROP", "ALTER", "INDEX", "REFERENCES", "SHOW VIEW", "TRIGGER"];
const PG_DB = ["CONNECT", "CREATE", "TEMPORARY"];
const PG_SCHEMA = ["USAGE", "CREATE"];
const PG_TABLE = ["SELECT", "INSERT", "UPDATE", "DELETE", "TRUNCATE", "REFERENCES", "TRIGGER"];
const GRANT_OPTION = "GRANT OPTION";

const truthy = (v: string | null | undefined) => v === "t" || v === "true" || v === "Y" || v === "1";
const sameScope = (a: PrivScope, b: PrivScope) => JSON.stringify(a) === JSON.stringify(b);

function genPassword() {
  const chars = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789-_.+!@#%";
  const a = new Uint32Array(20);
  crypto.getRandomValues(a);
  return Array.from(a, (n) => chars[n % chars.length]).join("");
}

interface Account {
  user: string;
  host: string;
  row: Record<string, string | null>;
}

/** Users/roles: list, account settings, privileges. Every change is previewed and confirmed. */
export function UsersView({ conn }: { conn: ConnectionConfig }) {
  const [users, setUsers] = useState<ResultSet | null>(null);
  const [caps, setCaps] = useState<UserCaps | null>(null);
  const [sel, setSel] = useState<Set<number>>(new Set());
  const [error, setError] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [pwFor, setPwFor] = useState<Account | null>(null);
  const [tick, setTick] = useState(0);
  const pg = conn.kind === "postgres";

  const reload = useCallback(() => {
    setError(null);
    sqlApi.listUsers(conn.id).then(setUsers, (e) => setError(errMsg(e)));
    sqlApi.userCaps(conn.id).then(setCaps, () => setCaps(null));
    setTick((t) => t + 1);
  }, [conn.id]);
  useEffect(reload, [reload]);

  const accounts: Account[] = useMemo(
    () =>
      users?.rows.map((r) => {
        const row = Object.fromEntries(users.columns.map((c, i) => [c.name, r[i]]));
        return { user: (pg ? row.role : row.user) ?? "", host: pg ? "" : (row.host ?? "%"), row };
      }) ?? [],
    [users, pg],
  );
  const idx = sel.size ? Math.min(...sel) : -1;
  const acc = accounts[idx] ?? null;
  const isMe = !!acc && !!caps && acc.user === caps.currentUser && (pg || acc.host === caps.currentHost);

  /** Preview → confirm (stronger when destructive/production) → apply → reload. */
  const run = async (ops: UserOp[], opts: { title: string; destructive?: boolean; typeName?: string; typeWhat?: string }) => {
    try {
      const st = await sqlApi.previewUserOps(conn.id, ops);
      if (!st.length) return true;
      const body = st.map((s) => s.display + ";").join("\n");
      const action = opts.title.replace(/\?$/, "");
      if (opts.typeName && (opts.destructive || conn.production)) {
        const ok = await confirmTyped({ action, target: conn.name, detail: body, name: opts.typeName, what: opts.typeWhat ?? "il nome dell'utente", button: "Esegui", production: conn.production });
        if (!ok) return false;
      } else if (
        !(await (conn.production
          ? confirmProd({ action, target: conn.name, detail: body, button: "Esegui" })
          : confirmDialog({ title: opts.title, body, danger: !!opts.destructive, confirmLabel: "Esegui" })))
      ) {
        return false;
      }
      await sqlApi.applyUserOps(conn.id, ops);
      reload();
      return true;
    } catch (e) {
      setError(errMsg(e));
      return false;
    }
  };

  const label = (a: Account) => (pg ? a.user : `'${a.user}'@'${a.host}'`);

  const rename = async (a: Account) => {
    const f = await formDialog({
      title: `Rinomina ${label(a)}`,
      fields: pg ? [{ name: "u", label: "Nuovo nome", value: a.user }] : [{ name: "u", label: "Utente", value: a.user }, { name: "h", label: "Host", value: a.host }],
      confirmLabel: "Avanti",
    });
    if (!f || (f.u === a.user && (pg || f.h === a.host))) return;
    const ok = await run([{ type: "rename", user: a.user, host: a.host, newUser: f.u.trim(), newHost: (f.h ?? "").trim() }], { title: "Rinominare l'utente?", destructive: true, typeName: a.user });
    if (ok) setSel(new Set());
  };

  const drop = async (a: Account) => {
    const fields = pg
      ? [
          {
            name: "to",
            label: "Riassegna gli oggetti posseduti a (solo nel database connesso)",
            options: [{ value: "", label: "— nessuno —" }, ...(caps?.roles ?? []).filter((r) => r !== a.user).map((r) => ({ value: r, label: r }))],
          },
        ]
      : [];
    const f = await formDialog({
      title: `${conn.production ? "PRODUZIONE — " : ""}Eliminare ${label(a)}?`,
      body: pg ? "Con «riassegna» vengono eseguiti anche REASSIGN OWNED e DROP OWNED (che revoca i suoi permessi in questo database)." : "L'utente perde subito l'accesso.",
      fields: [...fields, { name: "n", label: `Scrivi il nome dell'utente: ${a.user}` }],
      danger: true,
      confirmLabel: "Avanti",
    });
    if (!f || f.n.trim() !== a.user) return;
    const ok = await run([{ type: "drop", user: a.user, host: a.host, reassignTo: f.to || null }], { title: "Eliminare l'utente?", destructive: true, typeName: conn.production ? conn.name : undefined, typeWhat: "il nome della connessione" });
    if (ok) setSel(new Set());
  };

  const locked = acc ? (pg ? !truthy(acc.row.can_login) : truthy(acc.row.account_locked)) : false;

  return (
    <div className="flex h-full flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-zinc-200 px-3 py-1.5 dark:border-zinc-800">
        <span className="font-semibold">{pg ? "Ruoli" : "Utenti"}</span>
        {caps && (
          <span className="text-xs text-zinc-500">
            connesso come <span className="font-mono">{pg ? caps.currentUser : `${caps.currentUser}@${caps.currentHost}`}</span> · {caps.version}
          </span>
        )}
        {caps && !caps.canManage && (
          <span className="flex items-center gap-1 rounded bg-amber-100 px-1.5 py-0.5 text-xs text-amber-800 dark:bg-amber-950 dark:text-amber-300" title="Calcolato dai privilegi visibili: quelli ottenuti tramite ruoli non si vedono, decide il server.">
            <AlertTriangle className="size-3" /> potresti non avere i permessi per gestire gli utenti
          </span>
        )}
        <div className="flex-1" />
        <button className="btn px-2 py-1 text-xs" onClick={() => setCreating(true)}>
          <UserPlus className="size-3.5" /> Nuovo {pg ? "ruolo" : "utente"}
        </button>
        <button className="btn px-2 py-1 text-xs" onClick={reload} title="Aggiorna">
          <RefreshCw className="size-3.5" />
        </button>
      </div>
      {error && (
        <div className="flex items-start gap-2 bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">
          <pre className="flex-1 font-sans whitespace-pre-wrap">{error}</pre>
          <button onClick={() => setError(null)}>
            <X className="size-4" />
          </button>
        </div>
      )}
      <div className={`min-h-0 ${acc ? "h-2/5 shrink-0" : "flex-1"}`}>
        {users && <DataGrid columns={users.columns} rows={users.rows.map((cells) => ({ cells }))} selected={sel} onSelect={setSel} widthKey={`users:${conn.kind}`} />}
      </div>
      {acc && caps && (
        <div className="flex min-h-0 flex-1 flex-col border-t border-zinc-300 dark:border-zinc-700">
          <div className="flex flex-wrap items-center gap-2 bg-zinc-50 px-3 py-1.5 dark:bg-zinc-900">
            <span className="font-mono font-semibold">{label(acc)}</span>
            {isMe && <span className="rounded bg-sky-100 px-1.5 text-xs text-sky-800 dark:bg-sky-950 dark:text-sky-300">sei tu</span>}
            {locked && <span className="rounded bg-zinc-200 px-1.5 text-xs dark:bg-zinc-800">{pg ? "senza LOGIN" : "bloccato"}</span>}
            <div className="flex-1" />
            <button className="btn px-2 py-1 text-xs" onClick={() => setPwFor(acc)}>
              <KeyRound className="size-3.5" /> Password
            </button>
            <button className="btn px-2 py-1 text-xs" disabled={isMe} title={isMe ? "È l'utente di questa connessione" : undefined} onClick={() => rename(acc)}>
              <Pencil className="size-3.5" /> Rinomina
            </button>
            <button
              className="btn px-2 py-1 text-xs"
              disabled={isMe && !locked}
              onClick={() =>
                run([{ type: locked ? "unlock" : "lock", user: acc.user, host: acc.host }], {
                  title: locked ? "Sbloccare l'utente?" : "Bloccare l'utente?",
                  destructive: !locked,
                  typeName: locked ? undefined : acc.user,
                })
              }
            >
              {locked ? <Unlock className="size-3.5" /> : <Lock className="size-3.5" />} {locked ? "Sblocca" : "Blocca"}
            </button>
            <button className="btn btn-danger px-2 py-1 text-xs" disabled={isMe} onClick={() => drop(acc)}>
              <Trash2 className="size-3.5" /> Elimina
            </button>
          </div>
          <AccountDetail key={`${acc.user}@${acc.host}:${tick}`} conn={conn} caps={caps} acc={acc} run={run} />
        </div>
      )}
      {creating && caps && <CreateDialog caps={caps} onClose={() => setCreating(false)} run={run} />}
      {pwFor && caps && <PasswordDialog caps={caps} acc={pwFor} label={label(pwFor)} onClose={() => setPwFor(null)} run={run} />}
    </div>
  );
}

type Run = (ops: UserOp[], opts: { title: string; destructive?: boolean; typeName?: string }) => Promise<boolean>;

function AccountDetail({ conn, caps, acc, run }: { conn: ConnectionConfig; caps: UserCaps; acc: Account; run: Run }) {
  const pg = caps.flavor === "postgres";
  const [tab, setTab] = useState<"privs" | "account">("privs");
  const [privs, setPrivs] = useState<UserPrivileges | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    sqlApi.userPrivileges(conn.id, acc.user, acc.host).then(setPrivs, (e) => setError(errMsg(e)));
  }, [conn.id, acc.user, acc.host]);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex gap-1 border-b border-zinc-200 px-3 dark:border-zinc-800">
        {(
          [
            ["privs", "Permessi"],
            ["account", pg ? "Attributi e ruoli" : "Account"],
          ] as const
        ).map(([k, l]) => (
          <button key={k} className={`border-b-2 px-2 py-1 text-xs ${tab === k ? "border-sky-500 font-semibold" : "border-transparent text-zinc-500"}`} onClick={() => setTab(k)}>
            {l}
          </button>
        ))}
      </div>
      {error && <p className="bg-red-50 px-3 py-2 text-red-800 select-text dark:bg-red-950 dark:text-red-300">{error}</p>}
      <div className="min-h-0 flex-1 overflow-auto p-3">
        {tab === "privs" && privs && <PrivEditor conn={conn} caps={caps} acc={acc} privs={privs} run={run} />}
        {tab === "account" && (pg ? <RoleAttrsEditor caps={caps} acc={acc} privs={privs} run={run} /> : <MysqlAccount acc={acc} run={run} />)}
      </div>
    </div>
  );
}

// ---------- privileges ----------

type ScopeKind = "global" | "database" | "schema" | "table";

function scopeLabel(s: PrivScope) {
  switch (s.type) {
    case "global":
      return "globale (*.*)";
    case "database":
      return `database ${s.db}`;
    case "schema":
      return `schema ${s.schema}`;
    case "table":
      return `tabella ${s.schema}.${s.table}`;
    case "allTables":
      return `tutte le tabelle di ${s.schema}`;
  }
}

function PrivEditor({ conn, caps, acc, privs, run }: { conn: ConnectionConfig; caps: UserCaps; acc: Account; privs: UserPrivileges; run: Run }) {
  const pg = caps.flavor === "postgres";
  const [kind, setKind] = useState<ScopeKind>(pg ? "schema" : "database");
  const [schemas, setSchemas] = useState<string[]>([]);
  const [db, setDb] = useState("");
  const [tables, setTables] = useState<string[]>([]);
  const [table, setTable] = useState(""); // "" = all tables (Postgres) / none chosen
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [grantOpt, setGrantOpt] = useState(false);
  const [future, setFuture] = useState(false);

  useEffect(() => {
    sqlApi.listSchemas(conn.id).then((s) => {
      setSchemas(s.schemas);
      setDb((d) => d || s.current || s.schemas[0] || "");
    });
  }, [conn.id]);
  // Tables live in `db`: the schema (Postgres) or the database (MySQL).
  useEffect(() => {
    if (kind !== "table" || !db) return setTables([]);
    sqlApi.listObjects(conn.id, db).then((o) => setTables(o.filter((x) => x.kind === "table" || x.kind === "view").map((x) => x.name)));
  }, [conn.id, kind, db]);

  const scope: PrivScope | null = useMemo(() => {
    if (kind === "global") return pg ? null : { type: "global" };
    if (kind === "database") return db ? { type: "database", db } : null;
    if (kind === "schema") return db ? { type: "schema", schema: db } : null;
    if (!db) return null;
    if (!table) return pg ? { type: "allTables", schema: db } : null;
    return { type: "table", schema: db, table };
  }, [kind, db, table, pg]);

  /** Current privileges at the scope; for "all tables" the ones held on every table. */
  const current = useMemo(() => {
    if (!scope) return new Set<string>();
    if (scope.type === "allTables") {
      const per = tables.map((t) => privs.entries.find((e) => sameScope(e.scope, { type: "table", schema: scope.schema, table: t }))?.privs ?? []);
      if (!per.length) return new Set<string>();
      return new Set(per.reduce((a, b) => a.filter((p) => b.includes(p))));
    }
    const e = privs.entries.find((x) => sameScope(x.scope, scope));
    const s = new Set(e?.privs ?? []);
    if (!pg && e?.grantable.length) s.add(GRANT_OPTION);
    return s;
  }, [scope, privs, tables, pg]);

  useEffect(() => {
    setChecked(new Set(current));
    setGrantOpt(false);
    setFuture(false);
  }, [current]);

  const catalog = useMemo(() => {
    let base: string[];
    if (pg) base = kind === "database" ? PG_DB : kind === "schema" ? PG_SCHEMA : PG_TABLE;
    else base = kind === "global" ? [...MY_COMMON, ...MY_GLOBAL, GRANT_OPTION] : kind === "database" ? [...MY_COMMON, GRANT_OPTION] : [...MY_TABLE, GRANT_OPTION];
    // Keep anything the account already has (dynamic privileges, ALL PRIVILEGES, …).
    return [...base, ...[...current].filter((p) => !base.includes(p))];
  }, [pg, kind, current]);

  const added = [...checked].filter((p) => !current.has(p));
  const removed = [...current].filter((p) => !checked.has(p));
  const dirty = added.length > 0 || removed.length > 0;

  const save = async () => {
    if (!scope) return;
    const ops: UserOp[] = [];
    const base = { user: acc.user, host: acc.host, scope };
    const addPrivs = added.filter((p) => p !== GRANT_OPTION);
    const wantGo = pg ? grantOpt : added.includes(GRANT_OPTION);
    if (addPrivs.length || (!pg && wantGo)) {
      ops.push({ type: "grant", ...base, privs: addPrivs.length ? addPrivs : ["USAGE"], grantOption: wantGo, defaultPrivileges: future && scope.type === "allTables" });
    }
    if (removed.length) ops.push({ type: "revoke", ...base, privs: removed, defaultPrivileges: future && scope.type === "allTables" });
    const global = scope.type === "global";
    await run(ops, { title: `Permessi su ${scopeLabel(scope)}`, destructive: removed.length > 0, typeName: removed.length && global ? acc.user : undefined });
  };

  const kinds: [ScopeKind, string][] = pg
    ? [
        ["database", "Database"],
        ["schema", "Schema"],
        ["table", "Tabelle"],
      ]
    : [
        ["global", "Globale"],
        ["database", "Database"],
        ["table", "Tabella"],
      ];
  const containers = pg && kind === "database" ? caps.databases : schemas;

  return (
    <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
      <div>
        <div className="mb-2 flex flex-wrap items-end gap-2">
          <div className="flex overflow-hidden rounded-md border border-zinc-300 dark:border-zinc-700">
            {kinds.map(([k, l]) => (
              <button
                key={k}
                className={`px-2 py-1 text-xs ${kind === k ? "bg-sky-600 text-white" : "hover:bg-zinc-100 dark:hover:bg-zinc-800"}`}
                onClick={() => {
                  setKind(k);
                  setTable("");
                  if (pg && k === "database") setDb(caps.databases.includes(db) ? db : (conn.database ?? caps.databases[0] ?? ""));
                  else if (pg && kind === "database") setDb(schemas.includes("public") ? "public" : (schemas[0] ?? ""));
                }}
              >
                {l}
              </button>
            ))}
          </div>
          {kind !== "global" && (
            <select className="field w-auto py-1 text-xs" value={db} onChange={(e) => (setDb(e.target.value), setTable(""))}>
              {containers.map((s) => (
                <option key={s}>{s}</option>
              ))}
            </select>
          )}
          {kind === "table" && (
            <select className="field w-auto py-1 text-xs" value={table} onChange={(e) => setTable(e.target.value)}>
              <option value="">{pg ? "(tutte le tabelle)" : "— scegli —"}</option>
              {tables.map((t) => (
                <option key={t}>{t}</option>
              ))}
            </select>
          )}
        </div>
        {scope ? (
          <>
            <div className="grid grid-cols-2 gap-x-4 gap-y-0.5 text-xs sm:grid-cols-3">
              {catalog.map((p) => (
                <label key={p} className={`flex items-center gap-1.5 ${added.includes(p) ? "text-emerald-700 dark:text-emerald-400" : removed.includes(p) ? "text-red-600 line-through" : ""}`}>
                  <input
                    type="checkbox"
                    checked={checked.has(p)}
                    onChange={(e) => {
                      const n = new Set(checked);
                      if (e.target.checked) n.add(p);
                      else n.delete(p);
                      setChecked(n);
                    }}
                  />
                  <span className="font-mono">{p}</span>
                </label>
              ))}
            </div>
            <div className="mt-2 flex flex-wrap items-center gap-3 text-xs">
              <button className="text-sky-600 hover:underline" onClick={() => setChecked(new Set(catalog.filter((p) => p !== GRANT_OPTION && p !== "ALL PRIVILEGES")))}>
                tutti
              </button>
              <button className="text-sky-600 hover:underline" onClick={() => setChecked(new Set())}>
                nessuno
              </button>
              {pg && added.length > 0 && (
                <label className="flex items-center gap-1">
                  <input type="checkbox" checked={grantOpt} onChange={(e) => setGrantOpt(e.target.checked)} /> con GRANT OPTION
                </label>
              )}
              {scope.type === "allTables" && (
                <label className="flex items-center gap-1" title="ALTER DEFAULT PRIVILEGES: vale per le tabelle create in futuro dall'utente con cui sei connesso">
                  <input type="checkbox" checked={future} onChange={(e) => setFuture(e.target.checked)} /> anche le tabelle future
                </label>
              )}
              <div className="flex-1" />
              <button className="btn btn-primary px-2 py-1 text-xs" disabled={!dirty} onClick={save}>
                <Save className="size-3.5" /> Applica {dirty ? `(+${added.length} −${removed.length})` : ""}
              </button>
            </div>
            {scope.type === "allTables" && <p className="mt-2 text-xs text-zinc-500">Spuntati: i privilegi che ha su tutte le {tables.length} tabelle dello schema.</p>}
          </>
        ) : (
          <p className="text-xs text-zinc-500">{kind === "table" ? "Scegli una tabella." : "Scegli un ambito."}</p>
        )}
      </div>
      <div className="min-w-0 text-xs">
        <h4 className="mb-1 font-semibold">Permessi attuali</h4>
        {privs.entries.length === 0 && <p className="text-zinc-500">Nessun permesso esplicito.</p>}
        {privs.entries.map((e, i) => (
          <button
            key={i}
            className="block w-full truncate rounded px-1 py-0.5 text-left hover:bg-zinc-100 dark:hover:bg-zinc-800"
            title="Apri questo ambito"
            onClick={() => {
              const s = e.scope;
              if (s.type === "global") setKind("global");
              else if (s.type === "database") (setKind("database"), setDb(s.db));
              else if (s.type === "schema") (setKind("schema"), setDb(s.schema));
              else if (s.type === "table") (setKind("table"), setDb(s.schema), setTable(s.table));
            }}
          >
            <span className="text-zinc-500">{scopeLabel(e.scope)}:</span> <span className="font-mono">{e.privs.join(", ")}</span>
            {e.grantable.length > 0 && <span className="text-amber-600"> (grant option)</span>}
          </button>
        ))}
        {privs.memberOf.length > 0 && (
          <p className="mt-2">
            <span className="text-zinc-500">membro di:</span> <span className="font-mono">{privs.memberOf.join(", ")}</span>
          </p>
        )}
        {privs.grants.length > 0 && (
          <>
            <h4 className="mt-3 mb-1 font-semibold">SHOW GRANTS</h4>
            <pre className="overflow-auto rounded bg-zinc-100 p-2 font-mono text-[11px] whitespace-pre-wrap select-text dark:bg-zinc-900">{privs.grants.join(";\n")}</pre>
          </>
        )}
      </div>
    </div>
  );
}

// ---------- account settings ----------

function MysqlAccount({ acc, run }: { acc: Account; run: Run }) {
  const fields = Object.entries(acc.row).filter(([k]) => k !== "user" && k !== "host");
  return (
    <div className="text-xs">
      <table className="mb-3">
        <tbody>
          {fields.map(([k, v]) => (
            <tr key={k}>
              <td className="pr-4 text-zinc-500">{k}</td>
              <td className="font-mono">{v ?? "—"}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <button className="btn px-2 py-1 text-xs" onClick={() => run([{ type: "expirePassword", user: acc.user, host: acc.host }], { title: "Far scadere la password?" })}>
        Fai scadere la password (cambio obbligatorio al prossimo accesso)
      </button>
    </div>
  );
}

function RoleAttrsEditor({ caps, acc, privs, run }: { caps: UserCaps; acc: Account; privs: UserPrivileges | null; run: Run }) {
  const r = acc.row;
  const initial = {
    login: truthy(r.can_login),
    superuser: truthy(r.superuser),
    createdb: truthy(r.create_db),
    createrole: truthy(r.create_role),
    replication: truthy(r.replication),
    connLimit: Number(r.conn_limit ?? -1),
    validUntil: r.valid_until ?? "",
  };
  const [a, setA] = useState(initial);
  const [role, setRole] = useState("");
  const changed: RoleAttrs = {};
  for (const k of ["login", "superuser", "createdb", "createrole", "replication"] as const) if (a[k] !== initial[k]) changed[k] = a[k];
  if (a.connLimit !== initial.connLimit) changed.connLimit = a.connLimit;
  if (a.validUntil.trim() !== initial.validUntil) changed.validUntil = a.validUntil.trim();
  const dirty = Object.keys(changed).length > 0;
  const flags: [keyof typeof a, string][] = [
    ["login", "LOGIN (può connettersi)"],
    ["superuser", "SUPERUSER"],
    ["createdb", "CREATEDB"],
    ["createrole", "CREATEROLE"],
    ["replication", "REPLICATION"],
  ];
  const member = privs?.memberOf ?? [];
  return (
    <div className="grid gap-6 text-xs md:grid-cols-2">
      <div>
        <div className="mb-2 grid grid-cols-2 gap-1">
          {flags.map(([k, l]) => (
            <label key={k} className="flex items-center gap-1.5">
              <input type="checkbox" checked={a[k] as boolean} onChange={(e) => setA({ ...a, [k]: e.target.checked })} />
              <span className={k === "superuser" ? "text-red-600" : ""}>{l}</span>
            </label>
          ))}
        </div>
        <label className="mb-2 block">
          <span className="label">Limite connessioni (-1 = nessuno)</span>
          <input className="field w-32 py-1 text-xs" type="number" min={-1} value={a.connLimit} onChange={(e) => setA({ ...a, connLimit: Number(e.target.value) })} />
        </label>
        <label className="mb-3 block">
          <span className="label">Valido fino a (vuoto = sempre)</span>
          <input className="field py-1 font-mono text-xs" placeholder="2027-12-31 23:59:59" value={a.validUntil} onChange={(e) => setA({ ...a, validUntil: e.target.value })} />
        </label>
        <button
          className="btn btn-primary px-2 py-1 text-xs"
          disabled={!dirty}
          onClick={() => run([{ type: "setAttrs", user: acc.user, attrs: changed }], { title: "Modificare gli attributi?", destructive: changed.superuser === true || changed.login === false })}
        >
          <Save className="size-3.5" /> Salva attributi
        </button>
      </div>
      <div>
        <h4 className="mb-1 font-semibold">Membro dei ruoli</h4>
        {member.length === 0 && <p className="mb-2 text-zinc-500">Nessuno.</p>}
        {member.map((m) => (
          <div key={m} className="flex items-center gap-2 py-0.5">
            <span className="flex-1 font-mono">{m}</span>
            <button className="rounded p-0.5 text-red-600 hover:bg-red-100 dark:hover:bg-red-950" title="Rimuovi" onClick={() => run([{ type: "revokeRole", user: acc.user, role: m }], { title: `Togliere ${acc.user} da ${m}?`, destructive: true })}>
              <X className="size-3.5" />
            </button>
          </div>
        ))}
        <div className="mt-2 flex gap-2">
          <select className="field py-1 text-xs" value={role} onChange={(e) => setRole(e.target.value)}>
            <option value="">— aggiungi a un ruolo —</option>
            {caps.roles
              .filter((x) => x !== acc.user && !member.includes(x))
              .map((x) => (
                <option key={x}>{x}</option>
              ))}
          </select>
          <button className="btn px-2 py-1 text-xs" disabled={!role} onClick={() => run([{ type: "grantRole", user: acc.user, role }], { title: `Aggiungere ${acc.user} a ${role}?` }).then((ok) => ok && setRole(""))}>
            <Plus className="size-3.5" />
          </button>
        </div>
      </div>
    </div>
  );
}

// ---------- dialogs ----------

function PasswordFields({ pw, setPw, confirm, setConfirm }: { pw: string; setPw: (v: string) => void; confirm: string; setConfirm: (v: string) => void }) {
  const [show, setShow] = useState(false);
  return (
    <>
      <label className="mb-2 block">
        <span className="label">Password</span>
        <div className="flex gap-1">
          <input className="field font-mono" type={show ? "text" : "password"} autoComplete="new-password" value={pw} onChange={(e) => setPw(e.target.value)} />
          <button type="button" className="btn px-2" title={show ? "Nascondi" : "Mostra"} onClick={() => setShow(!show)}>
            {show ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
          </button>
          <button
            type="button"
            className="btn px-2"
            title="Genera password casuale (20 caratteri)"
            onClick={() => {
              const g = genPassword();
              setPw(g);
              setConfirm(g);
              setShow(true);
            }}
          >
            <Dices className="size-4" />
          </button>
        </div>
      </label>
      <label className="mb-2 block">
        <span className="label">Ripeti password</span>
        <input className="field font-mono" type={show ? "text" : "password"} autoComplete="new-password" value={confirm} onChange={(e) => setConfirm(e.target.value)} />
      </label>
      {confirm && pw !== confirm && <p className="mb-2 text-xs text-red-600">Le password non coincidono.</p>}
      {show && pw && (
        <button type="button" className="mb-2 text-xs text-sky-600 hover:underline" onClick={() => navigator.clipboard.writeText(pw)}>
          copia la password
        </button>
      )}
    </>
  );
}

function PluginSelect({ caps, value, onChange }: { caps: UserCaps; value: string; onChange: (v: string) => void }) {
  if (caps.flavor !== "mysql") return null;
  return (
    <label className="mb-2 block">
      <span className="label">Plugin di autenticazione</span>
      <select className="field" value={value} onChange={(e) => onChange(e.target.value)}>
        <option value="">(predefinito del server)</option>
        {[...new Set([...caps.plugins, "caching_sha2_password"])].map((p) => (
          <option key={p}>{p}</option>
        ))}
      </select>
    </label>
  );
}

function PasswordDialog({ caps, acc, label, onClose, run }: { caps: UserCaps; acc: Account; label: string; onClose: () => void; run: Run }) {
  const [pw, setPw] = useState("");
  const [confirm, setConfirm] = useState("");
  const [plugin, setPlugin] = useState("");
  const ok = pw.length > 0 && pw === confirm;
  const submit = async () => {
    if (ok && (await run([{ type: "setPassword", user: acc.user, host: acc.host, password: pw, plugin: plugin || null }], { title: `Cambiare la password di ${label}?` }))) onClose();
  };
  return (
    <Modal
      title={`Password di ${label}`}
      help="utenti#gestire-un-account"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-primary" disabled={!ok} onClick={submit}>
            Avanti
          </button>
        </>
      }
    >
      <PasswordFields pw={pw} setPw={setPw} confirm={confirm} setConfirm={setConfirm} />
      <PluginSelect caps={caps} value={plugin} onChange={setPlugin} />
      <p className="text-xs text-zinc-500">
        {caps.flavor === "postgres"
          ? "Viene inviata come hash SCRAM-SHA-256 calcolato qui: la password in chiaro non arriva al server né ai suoi log."
          : "Nell'anteprima e nei messaggi la password è sempre mascherata; non viene salvata nella cronologia."}
      </p>
    </Modal>
  );
}

function CreateDialog({ caps, onClose, run }: { caps: UserCaps; onClose: () => void; run: Run }) {
  const pg = caps.flavor === "postgres";
  const [user, setUser] = useState("");
  const [host, setHost] = useState("%");
  const [pw, setPw] = useState("");
  const [confirm, setConfirm] = useState("");
  const [plugin, setPlugin] = useState("");
  const [attrs, setAttrs] = useState({ login: true, createdb: false, createrole: false, connLimit: -1 });
  const ok = user.trim() && pw === confirm && (pg || host.trim()) && (pw.length > 0 || pg);
  const submit = async () => {
    const op: UserOp = {
      type: "create",
      user: user.trim(),
      host: host.trim(),
      password: pw || null,
      plugin: plugin || null,
      attrs: pg ? { login: attrs.login, createdb: attrs.createdb, createrole: attrs.createrole, connLimit: attrs.connLimit >= 0 ? attrs.connLimit : null } : {},
    };
    if (await run([op], { title: pg ? "Creare il ruolo?" : "Creare l'utente?" })) onClose();
  };
  return (
    <Modal
      title={pg ? "Nuovo ruolo" : "Nuovo utente"}
      help="utenti#creare-un-utente"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>
            Annulla
          </button>
          <button className="btn btn-primary" disabled={!ok} onClick={submit}>
            <UserPlus className="size-4" /> Avanti
          </button>
        </>
      }
    >
      <div className="mb-2 flex gap-2">
        <label className="flex-1">
          <span className="label">{pg ? "Nome ruolo" : "Utente"}</span>
          <input className="field font-mono" autoFocus value={user} onChange={(e) => setUser(e.target.value)} />
        </label>
        {!pg && (
          <label className="w-48">
            <span className="label">Host</span>
            <input className="field font-mono" value={host} onChange={(e) => setHost(e.target.value)} placeholder="% · localhost · 10.0.%" />
          </label>
        )}
      </div>
      <PasswordFields pw={pw} setPw={setPw} confirm={confirm} setConfirm={setConfirm} />
      <PluginSelect caps={caps} value={plugin} onChange={setPlugin} />
      {pg && (
        <div className="mb-2 flex flex-wrap items-center gap-4 text-sm">
          {(["login", "createdb", "createrole"] as const).map((k) => (
            <label key={k} className="flex items-center gap-1.5">
              <input type="checkbox" checked={attrs[k]} onChange={(e) => setAttrs({ ...attrs, [k]: e.target.checked })} /> {k.toUpperCase()}
            </label>
          ))}
          <label className="flex items-center gap-1.5">
            limite conn.
            <input className="field w-20 py-0.5" type="number" min={-1} value={attrs.connLimit} onChange={(e) => setAttrs({ ...attrs, connLimit: Number(e.target.value) })} />
          </label>
        </div>
      )}
      <p className="text-xs text-zinc-500">Dopo la creazione selezionalo nell'elenco per assegnare i permessi.</p>
    </Modal>
  );
}
