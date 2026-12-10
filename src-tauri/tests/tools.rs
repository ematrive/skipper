//! Structure changes, CSV import, search, column autocompletion. CONNECTOR_IT=1.
//! Works only in dedicated databases/tables (never on the dev seed).
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use connector_lib::drivers::ddl::{AlterOp, ColumnDef, DefaultValue};
use connector_lib::drivers::import::{import, CsvOptions, ImportMap, ImportRequest};
use connector_lib::drivers::search::{search, search_structure, SearchEvent, SearchRequest};
use connector_lib::drivers::{self, OpenConnection};
use connector_lib::jobs::Progress;
use connector_lib::model::*;
use connector_lib::ssh::{HostKeyPolicy, SshPool};
use tokio_util::sync::CancellationToken;

fn enabled() -> bool {
    std::env::var("CONNECTOR_IT").is_ok()
}

fn cfg(kind: DbKind, host: &str, user: &str, db: &str) -> ConnectionConfig {
    let key = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dev/ssh/id_ed25519").canonicalize().unwrap();
    ConnectionConfig {
        id: format!("{kind:?}"),
        server_id: String::new(),
        server_name: String::new(),
        name: format!("{kind:?}"),
        kind,
        group: "dev".into(),
        color: None,
        production: false,
        tags: vec![],
        host: host.into(),
        port: 0,
        username: user.into(),
        database: Some(db.into()),
        sqlite_path: None,
        redis_db: None,
        tls_insecure: None,
        ssh: Some(SshConfig { host: "127.0.0.1".into(), port: 2222, user: "dev".into(), auth: SshAuth::Key { path: key.to_string_lossy().into_owned() } }),
        notes: String::new(),
        app_path: None,
        start_path: None,
        s3: None,
        mqtt: None,
        influx: None,
        nodered: None,
        agent: None,
        read_only: false,
        share: None,
    }
}

fn pw(p: &str) -> ResolvedSecrets {
    ResolvedSecrets { db_password: Some(p.into()), ssh_secret: None }
}

async fn sql(c: &OpenConnection, q: &str) {
    let out = c.run_query("t", None, q.into(), 100, "q").await.unwrap();
    assert!(out.error.is_none(), "{q}: {:?}", out.error);
}

async fn one(c: &OpenConnection, q: &str) -> Vec<Option<String>> {
    c.fetch(q.into(), 10).await.unwrap().rows.into_iter().next().unwrap_or_default()
}

fn col(name: &str, ty: &str, nullable: bool, default: DefaultValue) -> ColumnDef {
    ColumnDef { name: name.into(), data_type: ty.into(), nullable, default, auto_increment: false, comment: None }
}

fn progress() -> Progress {
    Progress::new(Arc::new(|_| {}))
}

/// 5000 rows, BOM, `;`, quotes, accents, empty fields.
fn csv_file() -> String {
    let p = std::env::temp_dir().join(format!("connector-import-{}.csv", uuid::Uuid::new_v4()));
    let mut s = String::from("\u{feff}codice;nome;prezzo;nota\r\n");
    for i in 1..=5000 {
        let nota = if i % 2 == 0 { String::new() } else { format!("\"nota; {i}\nsu due righe\"") };
        s.push_str(&format!("C{i};Àlfa {i};{}.50;{nota}\r\n", i));
    }
    std::fs::write(&p, s).unwrap();
    p.to_string_lossy().into_owned()
}

async fn check_import(c: Arc<OpenConnection>, schema: &str, table: &str, path: &str) {
    let req = ImportRequest {
        schema: schema.into(),
        table: table.into(),
        csv: CsvOptions { path: path.into(), delimiter: None, header: true },
        columns: vec![
            ImportMap { index: 0, target: "code".into() },
            ImportMap { index: 1, target: "title".into() },
            ImportMap { index: 2, target: "price".into() },
            ImportMap { index: 3, target: "note".into() },
        ],
        empty_as_null: true,
        truncate: true,
        batch: Some(700),
    };
    let mut p = progress();
    let n = import(c.clone(), req, CancellationToken::new(), &mut p).await.unwrap();
    assert_eq!(n, 5000);
    assert_eq!(p.bytes, p.total.unwrap());
    let t = c.table_ref(schema, table);
    assert_eq!(one(&c, &format!("SELECT COUNT(*), COUNT(note) FROM {t}")).await, [Some("5000".into()), Some("2500".into())]);
    let r = one(&c, &format!("SELECT title, price, note FROM {t} WHERE code = 'C7'")).await;
    assert_eq!(r[0].as_deref(), Some("Àlfa 7"));
    assert!(r[1].as_deref().unwrap().starts_with("7.5"));
    assert_eq!(r[2].as_deref(), Some("nota; 7\nsu due righe"));
}

async fn run_search(c: &OpenConnection, schema: &str, term: &str, exact: bool, cancel: CancellationToken) -> Vec<SearchEvent> {
    let ev: Arc<Mutex<Vec<SearchEvent>>> = Default::default();
    let e2 = ev.clone();
    search(c, &SearchRequest { schema: schema.into(), term: term.into(), exact, limit_per_table: Some(5) }, cancel, move |e| e2.lock().unwrap().push(e))
        .await
        .unwrap();
    Arc::try_unwrap(ev).unwrap().into_inner().unwrap()
}

fn matched_tables(ev: &[SearchEvent]) -> Vec<String> {
    ev.iter().filter_map(|e| if let SearchEvent::Match { table, .. } = e { Some(table.clone()) } else { None }).collect()
}

fn hits(r: &connector_lib::drivers::search::StructSearch) -> Vec<String> {
    let mut v: Vec<String> = r.matches.iter().map(|m| format!("{}:{}:{}:{}", m.kind, m.object, m.name.clone().unwrap_or_default(), m.field)).collect();
    v.sort();
    v
}

#[tokio::test]
async fn structure_import_search() {
    if !enabled() {
        return;
    }
    let pool = SshPool::new(Some(std::env::temp_dir().join(format!("kh-{}", uuid::Uuid::new_v4()))), HostKeyPolicy::AcceptNew);
    let path = csv_file();

    // ---------- MySQL ----------
    let root = drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql", "root", "sinlog"), pw("rootpw")).await.unwrap();
    sql(&root, "DROP DATABASE IF EXISTS t6").await;
    sql(&root, "CREATE DATABASE t6").await;
    sql(&root, "CREATE TABLE t6.items (id INT AUTO_INCREMENT PRIMARY KEY, name VARCHAR(20), price DECIMAL(10,2), note TEXT)").await;
    let my = Arc::new(drivers::open(pool.clone(), cfg(DbKind::Mysql, "mysql", "root", "t6"), pw("rootpw")).await.unwrap());

    let cols = my.schema_columns("t6").await.unwrap();
    assert_eq!(cols["items"], ["id", "name", "price", "note"]);

    let ops = vec![
        AlterOp::AddColumn { def: col("code", "varchar(20)", true, DefaultValue::None), after: Some("id".into()) },
        AlterOp::ModifyColumn { name: "name".into(), old: col("name", "varchar(20)", true, DefaultValue::None), def: col("title", "varchar(100)", false, DefaultValue::Literal("—".into())) },
        AlterOp::AddIndex { name: "ix_code".into(), columns: vec!["code".into()], unique: false },
    ];
    let preview = my.preview_alter("t6", "items", &ops).unwrap();
    assert_eq!(preview.len(), 1);
    my.apply_alter("t6", "items", &ops).await.unwrap();
    let info = my.describe_table("t6", "items").await.unwrap();
    let names: Vec<_> = info.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["id", "code", "title", "price", "note"]);
    let title = info.columns.iter().find(|c| c.name == "title").unwrap();
    assert!(!title.nullable && title.data_type.contains("100") && title.default.as_deref() == Some("—"), "{title:?}");
    assert!(info.indexes.maps().iter().any(|m| m.get("index").cloned().flatten().as_deref() == Some("ix_code")));
    // A failing ALTER reports the statement.
    let e = my.apply_alter("t6", "items", &[AlterOp::DropColumn { name: "nope".into() }]).await.unwrap_err();
    assert!(format!("{e:#}").contains("DROP COLUMN `nope`"), "{e:#}");

    check_import(my.clone(), "t6", "items", &path).await;

    let ev = run_search(&my, "t6", "àlfa 12", false, CancellationToken::new()).await;
    assert_eq!(matched_tables(&ev), ["items"]);
    if let Some(SearchEvent::Match { result, columns, .. }) = ev.iter().find(|e| matches!(e, SearchEvent::Match { .. })) {
        assert_eq!(result.rows.len(), 5, "limit per table");
        assert!(columns.contains(&"title".to_string()));
    }
    let ev = run_search(&my, "t6", "C4999", true, CancellationToken::new()).await;
    assert_eq!(matched_tables(&ev), ["items"]);
    assert!(matches!(ev.last(), Some(SearchEvent::Done { matches: 1, cancelled: false, .. })));
    let ev = run_search(&my, "t6", "4999", true, CancellationToken::new()).await;
    assert!(matched_tables(&ev).contains(&"items".to_string()), "numeric id match");
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let ev = run_search(&my, "t6", "x", false, cancelled).await;
    assert!(matches!(ev.last(), Some(SearchEvent::Done { cancelled: true, .. })));

    // Structure search: names, comments, FK targets, view/routine/trigger bodies.
    sql(&root, "CREATE TABLE t6.orders (id INT PRIMARY KEY, item_id INT COMMENT 'articolo ordinato', CONSTRAINT fk_ord_item FOREIGN KEY (item_id) REFERENCES t6.items(id)) COMMENT 'ordini clienti'").await;
    sql(&root, "CREATE VIEW t6.v_cheap AS SELECT id FROM t6.items WHERE price < 5").await;
    sql(&root, "CREATE PROCEDURE t6.purge_orders() BEGIN DELETE FROM t6.orders WHERE id < 0; END").await;
    sql(&root, "CREATE TRIGGER t6.trg_ord BEFORE INSERT ON t6.orders FOR EACH ROW SET NEW.id = NEW.id").await;
    let r = search_structure(&my, "t6", "ORDERS").await.unwrap();
    assert_eq!(hits(&r), ["procedure:purge_orders::nome", "table:orders::nome", "trigger:trg_ord::dettaglio"], "{r:?}");
    let r = search_structure(&my, "t6", "items").await.unwrap();
    let h = hits(&r);
    for want in ["table:items::nome", "foreignKey:orders:fk_ord_item:dettaglio", "view:v_cheap::definizione"] {
        assert!(h.contains(&want.to_string()), "{want} not in {h:?}");
    }
    assert!(hits(&search_structure(&my, "t6", "articolo").await.unwrap()) == ["column:orders:item_id:commento"]);
    assert!(hits(&search_structure(&my, "t6", "ix_code").await.unwrap()) == ["index:items:ix_code:nome"]);
    assert!(search_structure(&my, "t6", "zzz_nothing").await.unwrap().matches.is_empty());
    sql(&root, "DROP TABLE t6.orders").await;

    my.apply_alter("t6", "items", &[AlterOp::DropIndex { name: "ix_code".into() }, AlterOp::DropColumn { name: "note".into() }]).await.unwrap();
    assert_eq!(my.describe_table("t6", "items").await.unwrap().columns.len(), 4);
    sql(&root, "DROP DATABASE t6").await;

    // ---------- Postgres ----------
    let pg = Arc::new(drivers::open(pool.clone(), cfg(DbKind::Postgres, "postgres", "sinlog", "sinlog"), pw("sinlogpw")).await.unwrap());
    sql(&pg, "DROP TABLE IF EXISTS t6_items").await;
    sql(&pg, "CREATE TABLE t6_items (id serial PRIMARY KEY, name varchar(20), price numeric(10,2), note text, qty integer)").await;
    let ops = vec![
        AlterOp::AddColumn { def: col("code", "varchar(20)", true, DefaultValue::None), after: None },
        AlterOp::ModifyColumn { name: "name".into(), old: col("name", "varchar(20)", true, DefaultValue::None), def: col("title", "varchar(100)", true, DefaultValue::None) },
        AlterOp::ModifyColumn { name: "qty".into(), old: col("qty", "integer", true, DefaultValue::None), def: col("qty", "bigint", false, DefaultValue::Expression("0".into())) },
        AlterOp::AddIndex { name: "t6_ix_code".into(), columns: vec!["code".into()], unique: true },
    ];
    pg.apply_alter("public", "t6_items", &ops).await.unwrap();
    let info = pg.describe_table("public", "t6_items").await.unwrap();
    let qty = info.columns.iter().find(|c| c.name == "qty").unwrap();
    assert!(qty.data_type.contains("bigint") && !qty.nullable && qty.default.as_deref() == Some("0"), "{qty:?}");
    assert!(info.columns.iter().any(|c| c.name == "title"));
    // Postgres DDL is transactional: a failure leaves nothing half-applied.
    let e = pg
        .apply_alter("public", "t6_items", &[AlterOp::AddColumn { def: col("tmp", "int", true, DefaultValue::None), after: None }, AlterOp::DropColumn { name: "nope".into() }])
        .await;
    assert!(e.is_err());
    assert!(!pg.describe_table("public", "t6_items").await.unwrap().columns.iter().any(|c| c.name == "tmp"));
    check_import(pg.clone(), "public", "t6_items", &path).await;
    let ev = run_search(&pg, "public", "ÀLFA 4", false, CancellationToken::new()).await;
    assert!(matched_tables(&ev).contains(&"t6_items".to_string()), "ILIKE is case-insensitive");
    assert!(pg.schema_columns("public").await.unwrap()["t6_items"].contains(&"code".to_string()));
    sql(&pg, "DROP FUNCTION IF EXISTS t6_total()").await;
    sql(&pg, "CREATE FUNCTION t6_total() RETURNS numeric LANGUAGE sql AS 'SELECT sum(price) FROM t6_items'").await;
    sql(&pg, "COMMENT ON COLUMN t6_items.price IS 'prezzo unitario'").await;
    let r = search_structure(&pg, "public", "t6_items").await.unwrap();
    let h = hits(&r);
    for want in ["table:t6_items::nome", "function:t6_total::definizione", "index:t6_items:t6_ix_code:definizione"] {
        assert!(h.contains(&want.to_string()), "{want} not in {h:?}");
    }
    assert_eq!(hits(&search_structure(&pg, "public", "UNITARIO").await.unwrap()), ["column:t6_items:price:commento"]);
    assert!(hits(&search_structure(&pg, "public", "bigint").await.unwrap()).contains(&"column:t6_items:qty:dettaglio".to_string()));
    sql(&pg, "DROP FUNCTION t6_total()").await;
    sql(&pg, "DROP TABLE t6_items").await;

    // ---------- SQLite ----------
    let db = std::env::temp_dir().join(format!("connector-t6-{}.db", uuid::Uuid::new_v4()));
    std::fs::File::create(&db).unwrap();
    let mut sc = cfg(DbKind::Sqlite, "", "", "");
    sc.ssh = None;
    sc.sqlite_path = Some(db.to_string_lossy().into());
    let lite = drivers::open(pool.clone(), sc, pw("")).await.unwrap();
    sql(&lite, "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT)").await;
    lite.apply_alter("main", "items", &[
        AlterOp::AddColumn { def: col("code", "TEXT", true, DefaultValue::None), after: None },
        AlterOp::ModifyColumn { name: "name".into(), old: col("name", "TEXT", true, DefaultValue::None), def: col("title", "TEXT", true, DefaultValue::None) },
        AlterOp::AddIndex { name: "ix_code".into(), columns: vec!["code".into()], unique: false },
    ])
    .await
    .unwrap();
    assert_eq!(lite.schema_columns("main").await.unwrap()["items"], ["id", "title", "code"]);
    sql(&lite, "CREATE VIEW v_titles AS SELECT title FROM items").await;
    let h = hits(&search_structure(&lite, "main", "title").await.unwrap());
    assert_eq!(h, ["column:items:title:nome", "column:v_titles:title:nome", "view:v_titles::nome"], "{h:?}");
    assert_eq!(hits(&search_structure(&lite, "main", "FROM items").await.unwrap()), ["view:v_titles::definizione"]);
    assert_eq!(hits(&search_structure(&lite, "main", "ix_").await.unwrap()), ["index:items:ix_code:nome"]);
    assert!(lite.preview_alter("main", "items", &[AlterOp::ModifyColumn { name: "code".into(), old: col("code", "TEXT", true, DefaultValue::None), def: col("code", "INTEGER", true, DefaultValue::None) }]).is_err());
    let _ = std::fs::remove_file(&path);
}
