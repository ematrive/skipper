//! Schema introspection for MySQL / Postgres / SQLite / SQL Server.
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

use super::sql::{quote_ident as qi, quote_lit as ql, Cell, ResultSet};
use super::OpenConnection;
use crate::model::DbKind;

const META_LIMIT: usize = 100_000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaList {
    pub schemas: Vec<String>,
    pub current: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DbObject {
    pub name: String,
    /// table | view | procedure | function | trigger
    pub kind: String,
    pub row_estimate: Option<String>,
    pub size_bytes: Option<String>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default: Option<String>,
    pub primary_key: bool,
    pub auto_increment: bool,
    pub generated: bool,
    pub comment: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableInfo {
    pub columns: Vec<ColumnInfo>,
    pub indexes: ResultSet,
    pub foreign_keys: ResultSet,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseOptions {
    #[serde(default)]
    pub limit: Option<u64>,
    #[serde(default)]
    pub offset: Option<u64>,
    /// Raw SQL condition typed by the user (it is their DB: no sandboxing needed).
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default)]
    pub order_by: Option<String>,
    #[serde(default)]
    pub order_desc: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseResult {
    pub sql: String,
    pub result: ResultSet,
}

fn s(m: &std::collections::HashMap<String, Cell>, k: &str) -> Option<String> {
    m.get(k).cloned().flatten()
}

fn non_neg(v: Option<String>) -> Option<String> {
    v.filter(|x| !x.starts_with('-'))
}

impl OpenConnection {
    /// table -> column names, in one query (editor autocompletion).
    pub async fn schema_columns(&self, schema: &str) -> Result<std::collections::BTreeMap<String, Vec<String>>> {
        let k = self.config.kind;
        let lit = super::sql::quote_lit(k, schema);
        let sql = match k {
            DbKind::Mysql => format!("SELECT TABLE_NAME, COLUMN_NAME FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = {lit} ORDER BY TABLE_NAME, ORDINAL_POSITION"),
            DbKind::Postgres => format!("SELECT table_name, column_name FROM information_schema.columns WHERE table_schema = {lit} ORDER BY table_name, ordinal_position"),
            DbKind::Sqlite => "SELECT m.name, p.name FROM sqlite_master m JOIN pragma_table_info(m.name) p WHERE m.type IN ('table', 'view') ORDER BY m.name, p.cid".into(),
            DbKind::Mssql => format!(
                "SELECT o.name, c.name FROM sys.columns c JOIN sys.objects o ON o.object_id = c.object_id JOIN sys.schemas s ON s.schema_id = o.schema_id \
                 WHERE s.name = {lit} AND o.type IN ('U','V') ORDER BY o.name, c.column_id"
            ),
            DbKind::Oracle => format!("SELECT table_name, column_name FROM all_tab_columns WHERE owner = {lit} ORDER BY table_name, column_id"),
            DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => anyhow::bail!("non è una connessione SQL"),
        };
        let mut out: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for r in self.fetch(sql, 200_000).await?.rows {
            if let (Some(t), Some(c)) = (r.first().cloned().flatten(), r.get(1).cloned().flatten()) {
                out.entry(t).or_default().push(c);
            }
        }
        Ok(out)
    }
}

impl OpenConnection {
    pub fn table_ref(&self, schema: &str, table: &str) -> String {
        let k = self.config.kind;
        match k {
            DbKind::Sqlite if schema.is_empty() || schema == "main" => qi(k, table),
            _ if schema.is_empty() => qi(k, table),
            _ => format!("{}.{}", qi(k, schema), qi(k, table)),
        }
    }

    pub async fn list_schemas(&self) -> Result<SchemaList> {
        let k = self.config.kind;
        let (sql, current) = match k {
            DbKind::Mysql => (
                "SELECT SCHEMA_NAME AS name FROM information_schema.SCHEMATA ORDER BY 1",
                self.config.database.clone().filter(|d| !d.is_empty()),
            ),
            DbKind::Postgres => (
                "SELECT nspname AS name FROM pg_namespace WHERE nspname NOT LIKE 'pg\\_%' AND nspname <> 'information_schema' ORDER BY 1",
                Some("public".to_string()),
            ),
            DbKind::Sqlite => ("SELECT name FROM pragma_database_list ORDER BY seq", Some("main".to_string())),
            DbKind::Mssql => {
                // Fixed database-role schemas (db_owner…) have ids >= 16384.
                let rs = self.fetch("SELECT SCHEMA_NAME() AS name".into(), 1).await?;
                let current = rs.rows.first().and_then(|r| r.first().cloned().flatten()).or(Some("dbo".into()));
                ("SELECT name FROM sys.schemas WHERE schema_id < 16384 AND name NOT IN ('sys', 'INFORMATION_SCHEMA', 'guest') ORDER BY name", current)
            }
            DbKind::Oracle => {
                let rs = self.fetch("SELECT SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA') AS name FROM dual".into(), 1).await?;
                let current = rs.rows.first().and_then(|r| r.first().cloned().flatten());
                // Schemas with objects, without Oracle's own (12c+), plus the user's even when empty.
                (
                    "SELECT DISTINCT owner AS name FROM all_objects WHERE owner NOT IN (SELECT username FROM all_users WHERE oracle_maintained = 'Y') \
                     UNION SELECT SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA') FROM dual ORDER BY 1",
                    current,
                )
            }
            DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => bail!("non è una connessione SQL"),
        };
        let rs = self.fetch(sql.to_string(), META_LIMIT).await?;
        let schemas = rs.maps().iter().filter_map(|m| s(m, "name")).collect();
        Ok(SchemaList { schemas, current })
    }

    /// Databases of a Postgres server the user may connect to (`schemas`) and the one in use.
    pub async fn list_databases(&self) -> Result<SchemaList> {
        if self.config.kind != DbKind::Postgres {
            bail!("solo per PostgreSQL");
        }
        let cur = self.fetch("SELECT current_database()::text AS name".into(), 1).await?;
        let current = cur.maps().iter().find_map(|m| s(m, "name"));
        let rs = self
            .fetch("SELECT datname::text AS name FROM pg_database WHERE datallowconn AND NOT datistemplate AND has_database_privilege(datname, 'CONNECT') ORDER BY 1".into(), META_LIMIT)
            .await;
        // Without the rights to read the catalog: just the database in use.
        let mut schemas: Vec<String> = rs.map(|rs| rs.maps().iter().filter_map(|m| s(m, "name")).collect()).unwrap_or_default();
        if let Some(c) = current.as_ref().filter(|c| !schemas.contains(c)) {
            schemas.push(c.clone());
        }
        Ok(SchemaList { schemas, current })
    }

    pub async fn list_objects(&self, schema: &str) -> Result<Vec<DbObject>> {
        let k = self.config.kind;
        let l = ql(k, schema);
        let queries: Vec<String> = match k {
            DbKind::Mysql => vec![
                format!("SELECT TABLE_NAME AS name, IF(TABLE_TYPE='VIEW','view','table') AS kind, TABLE_ROWS AS row_estimate, DATA_LENGTH + INDEX_LENGTH AS size, TABLE_COMMENT AS comment FROM information_schema.TABLES WHERE TABLE_SCHEMA = {l}"),
                format!("SELECT ROUTINE_NAME AS name, LOWER(ROUTINE_TYPE) AS kind, NULL AS row_estimate, NULL AS size, ROUTINE_COMMENT AS comment FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA = {l}"),
                format!("SELECT TRIGGER_NAME AS name, 'trigger' AS kind, NULL AS row_estimate, NULL AS size, CONCAT(ACTION_TIMING, ' ', EVENT_MANIPULATION, ' ON ', EVENT_OBJECT_TABLE) AS comment FROM information_schema.TRIGGERS WHERE TRIGGER_SCHEMA = {l}"),
            ],
            DbKind::Postgres => vec![
                format!("SELECT c.relname AS name, CASE WHEN c.relkind IN ('v','m') THEN 'view' ELSE 'table' END AS kind, c.reltuples::bigint AS row_estimate, pg_total_relation_size(c.oid) AS size, obj_description(c.oid, 'pg_class') AS comment FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {l} AND c.relkind IN ('r','p','v','m','f')"),
                format!("SELECT p.proname AS name, CASE p.prokind WHEN 'p' THEN 'procedure' ELSE 'function' END AS kind, NULL AS row_estimate, NULL AS size, obj_description(p.oid, 'pg_proc') AS comment FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {l} AND p.prokind IN ('f','p')"),
                format!("SELECT t.tgname AS name, 'trigger' AS kind, NULL AS row_estimate, NULL AS size, 'ON ' || c.relname AS comment FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid JOIN pg_namespace n ON n.oid = c.relnamespace WHERE NOT t.tgisinternal AND n.nspname = {l}"),
            ],
            DbKind::Sqlite => vec![format!(
                "SELECT name, type AS kind, NULL AS row_estimate, NULL AS size, CASE WHEN type = 'trigger' THEN 'ON ' || tbl_name END AS comment FROM {}.sqlite_master WHERE type IN ('table','view','trigger') AND name NOT LIKE 'sqlite_%'",
                qi(k, if schema.is_empty() { "main" } else { schema })
            )],
            DbKind::Mssql => {
                let objs = format!("FROM sys.objects o JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE s.name = {l} AND o.is_ms_shipped = 0");
                vec![
                    // Sizes need VIEW DEFINITION: without it the subqueries just return NULL.
                    format!(
                        "SELECT o.name AS name, CASE WHEN o.type = 'V' THEN 'view' ELSE 'table' END AS kind, \
                         (SELECT SUM(p.rows) FROM sys.partitions p WHERE p.object_id = o.object_id AND p.index_id IN (0, 1)) AS row_estimate, \
                         (SELECT SUM(a.total_pages) * CAST(8192 AS bigint) FROM sys.partitions p JOIN sys.allocation_units a \
                            ON a.container_id = CASE WHEN a.type = 2 THEN p.partition_id ELSE p.hobt_id END WHERE p.object_id = o.object_id) AS size, \
                         (SELECT CAST(ep.value AS nvarchar(4000)) FROM sys.extended_properties ep WHERE ep.class = 1 AND ep.major_id = o.object_id AND ep.minor_id = 0 AND ep.name = 'MS_Description') AS comment \
                         {objs} AND o.type IN ('U', 'V')"
                    ),
                    format!("SELECT o.name AS name, CASE WHEN o.type = 'P' THEN 'procedure' ELSE 'function' END AS kind, NULL AS row_estimate, NULL AS size, NULL AS comment {objs} AND o.type IN ('P', 'FN', 'IF', 'TF')"),
                    format!("SELECT o.name AS name, 'trigger' AS kind, NULL AS row_estimate, NULL AS size, 'ON ' + OBJECT_NAME(o.parent_object_id) AS comment {objs} AND o.type = 'TR'"),
                ]
            }
            DbKind::Oracle => vec![
                // num_rows comes from the last statistics gathering.
                format!(
                    "SELECT t.table_name AS name, 'table' AS kind, t.num_rows AS row_estimate, NULL AS \"SIZE\", c.comments AS \"COMMENT\" \
                     FROM all_tables t LEFT JOIN all_tab_comments c ON c.owner = t.owner AND c.table_name = t.table_name \
                     WHERE t.owner = {l} AND t.nested = 'NO' AND t.secondary = 'N' AND t.dropped = 'NO'"
                ),
                format!(
                    "SELECT v.view_name AS name, 'view' AS kind, NULL AS row_estimate, NULL AS \"SIZE\", c.comments AS \"COMMENT\" \
                     FROM all_views v LEFT JOIN all_tab_comments c ON c.owner = v.owner AND c.table_name = v.view_name WHERE v.owner = {l}"
                ),
                // Packages are listed with the procedures (the DDL shows spec and body).
                format!(
                    "SELECT object_name AS name, CASE object_type WHEN 'FUNCTION' THEN 'function' ELSE 'procedure' END AS kind, NULL AS row_estimate, NULL AS \"SIZE\", \
                     CASE object_type WHEN 'PACKAGE' THEN 'package' END AS \"COMMENT\" FROM all_objects \
                     WHERE owner = {l} AND object_type IN ('PROCEDURE', 'FUNCTION', 'PACKAGE')"
                ),
                format!("SELECT trigger_name AS name, 'trigger' AS kind, NULL AS row_estimate, NULL AS \"SIZE\", 'ON ' || table_name AS \"COMMENT\" FROM all_triggers WHERE owner = {l}"),
            ],
            DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => bail!("non è una connessione SQL"),
        };
        let mut out = vec![];
        for q in queries {
            for m in self.fetch(q, META_LIMIT).await?.maps() {
                out.push(DbObject {
                    name: s(&m, "name").unwrap_or_default(),
                    kind: s(&m, "kind").unwrap_or_default(),
                    row_estimate: non_neg(s(&m, "row_estimate")),
                    size_bytes: s(&m, "size"),
                    comment: s(&m, "comment").filter(|c| !c.is_empty()),
                });
            }
        }
        out.sort_by_key(|o| (kind_order(&o.kind), o.name.to_lowercase()));
        Ok(out)
    }

    pub async fn columns(&self, schema: &str, table: &str) -> Result<Vec<ColumnInfo>> {
        let k = self.config.kind;
        let sql = match k {
            DbKind::Mysql => format!(
                "SELECT COLUMN_NAME AS name, COLUMN_TYPE AS type, IS_NULLABLE AS nullable, COLUMN_KEY AS ckey, COLUMN_DEFAULT AS dflt, EXTRA AS extra, COLUMN_COMMENT AS comment FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {} ORDER BY ORDINAL_POSITION",
                ql(k, schema), ql(k, table)
            ),
            DbKind::Postgres => format!(
                "SELECT a.attname AS name, format_type(a.atttypid, a.atttypmod) AS type, CASE WHEN a.attnotnull THEN 'NO' ELSE 'YES' END AS nullable, \
                 CASE WHEN EXISTS (SELECT 1 FROM pg_index i WHERE i.indrelid = a.attrelid AND i.indisprimary AND a.attnum = ANY(i.indkey)) THEN 'PRI' ELSE '' END AS ckey, \
                 pg_get_expr(d.adbin, d.adrelid) AS dflt, \
                 CASE WHEN a.attidentity IN ('a','d') THEN 'auto_increment' WHEN a.attgenerated = 's' THEN 'GENERATED' ELSE '' END AS extra, \
                 col_description(a.attrelid, a.attnum) AS comment \
                 FROM pg_attribute a LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
                 WHERE a.attrelid = {}::regclass AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum",
                ql(k, &self.table_ref(schema, table))
            ),
            DbKind::Sqlite => format!(
                "SELECT name, type, CASE WHEN \"notnull\" = 1 THEN 'NO' ELSE 'YES' END AS nullable, CASE WHEN pk > 0 THEN 'PRI' ELSE '' END AS ckey, dflt_value AS dflt, CASE WHEN hidden IN (2,3) THEN 'GENERATED' ELSE '' END AS extra, NULL AS comment FROM pragma_table_xinfo({}) ORDER BY cid",
                ql(k, table)
            ),
            DbKind::Mssql => format!(
                "SELECT c.name AS name, \
                 CASE WHEN ty.name IN ('varchar', 'char', 'varbinary', 'binary') THEN ty.name + '(' + CASE WHEN c.max_length = -1 THEN 'max' ELSE CAST(c.max_length AS varchar(10)) END + ')' \
                      WHEN ty.name IN ('nvarchar', 'nchar') THEN ty.name + '(' + CASE WHEN c.max_length = -1 THEN 'max' ELSE CAST(c.max_length / 2 AS varchar(10)) END + ')' \
                      WHEN ty.name IN ('decimal', 'numeric') THEN ty.name + '(' + CAST(c.precision AS varchar(10)) + ',' + CAST(c.scale AS varchar(10)) + ')' \
                      WHEN ty.name IN ('datetime2', 'time', 'datetimeoffset') THEN ty.name + '(' + CAST(c.scale AS varchar(10)) + ')' \
                      ELSE ty.name END AS type, \
                 CASE WHEN c.is_nullable = 1 THEN 'YES' ELSE 'NO' END AS nullable, \
                 CASE WHEN EXISTS (SELECT 1 FROM sys.index_columns ic JOIN sys.indexes i ON i.object_id = ic.object_id AND i.index_id = ic.index_id \
                      WHERE i.is_primary_key = 1 AND ic.object_id = c.object_id AND ic.column_id = c.column_id) THEN 'PRI' ELSE '' END AS ckey, \
                 OBJECT_DEFINITION(c.default_object_id) AS dflt, \
                 CASE WHEN c.is_identity = 1 THEN 'auto_increment' WHEN c.is_computed = 1 OR ty.name = 'timestamp' THEN 'GENERATED' ELSE '' END AS extra, \
                 (SELECT CAST(ep.value AS nvarchar(4000)) FROM sys.extended_properties ep WHERE ep.class = 1 AND ep.major_id = c.object_id AND ep.minor_id = c.column_id AND ep.name = 'MS_Description') AS comment \
                 FROM sys.columns c JOIN sys.types ty ON ty.user_type_id = c.user_type_id \
                 WHERE c.object_id = OBJECT_ID({}) ORDER BY c.column_id",
                ql(k, &self.table_ref(schema, table))
            ),
            DbKind::Oracle => format!(
                "SELECT c.column_name AS name, \
                 CASE WHEN c.data_type IN ('VARCHAR2', 'NVARCHAR2', 'CHAR', 'NCHAR') THEN c.data_type || '(' || c.char_length || ')' \
                      WHEN c.data_type = 'RAW' THEN 'RAW(' || c.data_length || ')' \
                      WHEN c.data_type = 'NUMBER' AND c.data_precision IS NOT NULL THEN 'NUMBER(' || c.data_precision || ',' || c.data_scale || ')' \
                      WHEN c.data_type = 'NUMBER' AND c.data_scale = 0 THEN 'INTEGER' \
                      ELSE c.data_type END AS type, \
                 CASE WHEN c.nullable = 'Y' THEN 'YES' ELSE 'NO' END AS nullable, \
                 CASE WHEN EXISTS (SELECT 1 FROM all_constraints k JOIN all_cons_columns kc ON kc.owner = k.owner AND kc.constraint_name = k.constraint_name \
                      WHERE k.owner = c.owner AND k.table_name = c.table_name AND k.constraint_type = 'P' AND kc.column_name = c.column_name) THEN 'PRI' END AS ckey, \
                 c.data_default AS dflt, \
                 CASE WHEN c.identity_column = 'YES' THEN 'auto_increment' WHEN c.virtual_column = 'YES' THEN 'GENERATED' END AS extra, \
                 cc.comments AS \"COMMENT\" \
                 FROM all_tab_cols c LEFT JOIN all_col_comments cc ON cc.owner = c.owner AND cc.table_name = c.table_name AND cc.column_name = c.column_name \
                 WHERE c.owner = {} AND c.table_name = {} AND c.hidden_column = 'NO' ORDER BY c.column_id",
                ql(k, schema),
                ql(k, table)
            ),
            DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => bail!("non è una connessione SQL"),
        };
        let mut cols: Vec<ColumnInfo> = self
            .fetch(sql, META_LIMIT)
            .await?
            .maps()
            .iter()
            .map(|m| {
                let extra = s(m, "extra").unwrap_or_default();
                let dflt = s(m, "dflt");
                ColumnInfo {
                    name: s(m, "name").unwrap_or_default(),
                    data_type: s(m, "type").unwrap_or_default(),
                    nullable: s(m, "nullable").as_deref() == Some("YES"),
                    primary_key: s(m, "ckey").as_deref() == Some("PRI"),
                    auto_increment: extra.contains("auto_increment")
                        || dflt.as_deref().is_some_and(|d| d.starts_with("nextval(")),
                    generated: extra.to_uppercase().contains("GENERATED"),
                    default: dflt,
                    comment: s(m, "comment").filter(|c| !c.is_empty()),
                }
            })
            .collect();
        // SQLite: a single INTEGER PRIMARY KEY is the rowid alias (auto-assigned).
        if k == DbKind::Sqlite {
            let pks: Vec<usize> = cols.iter().enumerate().filter(|(_, c)| c.primary_key).map(|(i, _)| i).collect();
            if let [i] = pks[..]
                && cols[i].data_type.eq_ignore_ascii_case("INTEGER")
            {
                cols[i].auto_increment = true;
            }
        }
        if cols.is_empty() {
            bail!("tabella {table} non trovata o senza colonne visibili");
        }
        Ok(cols)
    }

    pub async fn describe_table(&self, schema: &str, table: &str) -> Result<TableInfo> {
        let k = self.config.kind;
        let columns = self.columns(schema, table).await?;
        let (idx, fk) = match k {
            DbKind::Mysql => (
                format!("SELECT INDEX_NAME AS `index`, GROUP_CONCAT(COLUMN_NAME ORDER BY SEQ_IN_INDEX) AS `columns`, IF(NON_UNIQUE = 0, 'UNIQUE', '') AS `unique`, INDEX_TYPE AS `type` FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {} GROUP BY INDEX_NAME, NON_UNIQUE, INDEX_TYPE ORDER BY INDEX_NAME = 'PRIMARY' DESC, INDEX_NAME", ql(k, schema), ql(k, table)),
                format!("SELECT CONSTRAINT_NAME AS `constraint`, COLUMN_NAME AS `column`, CONCAT(REFERENCED_TABLE_SCHEMA, '.', REFERENCED_TABLE_NAME, '(', REFERENCED_COLUMN_NAME, ')') AS `references` FROM information_schema.KEY_COLUMN_USAGE WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {} AND REFERENCED_TABLE_NAME IS NOT NULL ORDER BY CONSTRAINT_NAME, ORDINAL_POSITION", ql(k, schema), ql(k, table)),
            ),
            DbKind::Postgres => {
                let r = ql(k, &self.table_ref(schema, table));
                (
                    format!("SELECT indexname AS index, indexdef AS definition FROM pg_indexes WHERE schemaname = {} AND tablename = {} ORDER BY indexname", ql(k, schema), ql(k, table)),
                    format!("SELECT conname AS constraint, pg_get_constraintdef(oid) AS definition FROM pg_constraint WHERE conrelid = {r}::regclass AND contype = 'f' ORDER BY conname"),
                )
            }
            DbKind::Sqlite => (
                format!("SELECT name AS \"index\", CASE \"unique\" WHEN 1 THEN 'UNIQUE' ELSE '' END AS \"unique\", origin FROM pragma_index_list({})", ql(k, table)),
                format!("SELECT id, \"from\" AS \"column\", \"table\" || '(' || \"to\" || ')' AS \"references\", on_update, on_delete FROM pragma_foreign_key_list({})", ql(k, table)),
            ),
            DbKind::Mssql => {
                let r = ql(k, &self.table_ref(schema, table));
                (
                    // FOR XML PATH instead of STRING_AGG: SQL Server 2016 has no STRING_AGG.
                    format!(
                        "SELECT i.name AS [index], STUFF((SELECT ', ' + c.name + CASE WHEN ic.is_descending_key = 1 THEN ' DESC' ELSE '' END \
                           FROM sys.index_columns ic JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id \
                           WHERE ic.object_id = i.object_id AND ic.index_id = i.index_id AND ic.is_included_column = 0 ORDER BY ic.key_ordinal \
                           FOR XML PATH(''), TYPE).value('.', 'nvarchar(max)'), 1, 2, '') AS [columns], \
                         CASE WHEN i.is_primary_key = 1 THEN 'PRIMARY KEY' WHEN i.is_unique = 1 THEN 'UNIQUE' ELSE '' END AS [unique], i.type_desc AS [type] \
                         FROM sys.indexes i WHERE i.object_id = OBJECT_ID({r}) AND i.type > 0 ORDER BY i.is_primary_key DESC, i.name"
                    ),
                    format!(
                        "SELECT fk.name AS [constraint], pc.name AS [column], \
                         OBJECT_SCHEMA_NAME(fk.referenced_object_id) + '.' + OBJECT_NAME(fk.referenced_object_id) + '(' + rc.name + ')' AS [references], \
                         fk.update_referential_action_desc AS on_update, fk.delete_referential_action_desc AS on_delete \
                         FROM sys.foreign_keys fk JOIN sys.foreign_key_columns fkc ON fkc.constraint_object_id = fk.object_id \
                         JOIN sys.columns pc ON pc.object_id = fkc.parent_object_id AND pc.column_id = fkc.parent_column_id \
                         JOIN sys.columns rc ON rc.object_id = fkc.referenced_object_id AND rc.column_id = fkc.referenced_column_id \
                         WHERE fk.parent_object_id = OBJECT_ID({r}) ORDER BY fk.name, fkc.constraint_column_id"
                    ),
                )
            }
            DbKind::Oracle => {
                let (s, t) = (ql(k, schema), ql(k, table));
                (
                    format!(
                        "SELECT i.index_name AS \"index\", LISTAGG(ic.column_name, ', ') WITHIN GROUP (ORDER BY ic.column_position) AS \"columns\", \
                         CASE WHEN EXISTS (SELECT 1 FROM all_constraints k WHERE k.owner = i.table_owner AND k.table_name = i.table_name AND k.constraint_type = 'P' AND k.index_name = i.index_name) \
                              THEN 'PRIMARY KEY' WHEN i.uniqueness = 'UNIQUE' THEN 'UNIQUE' END AS \"unique\", i.index_type AS \"type\" \
                         FROM all_indexes i JOIN all_ind_columns ic ON ic.index_owner = i.owner AND ic.index_name = i.index_name \
                         WHERE i.table_owner = {s} AND i.table_name = {t} GROUP BY i.index_name, i.uniqueness, i.index_type, i.table_owner, i.table_name ORDER BY 1"
                    ),
                    format!(
                        "SELECT c.constraint_name AS \"constraint\", cc.column_name AS \"column\", r.owner || '.' || r.table_name || '(' || rc.column_name || ')' AS \"references\", \
                         c.delete_rule AS on_delete \
                         FROM all_constraints c JOIN all_cons_columns cc ON cc.owner = c.owner AND cc.constraint_name = c.constraint_name \
                         JOIN all_constraints r ON r.owner = c.r_owner AND r.constraint_name = c.r_constraint_name \
                         JOIN all_cons_columns rc ON rc.owner = r.owner AND rc.constraint_name = r.constraint_name AND rc.position = cc.position \
                         WHERE c.owner = {s} AND c.table_name = {t} AND c.constraint_type = 'R' ORDER BY c.constraint_name, cc.position"
                    ),
                )
            }
            DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => bail!("non è una connessione SQL"),
        };
        Ok(TableInfo {
            columns,
            indexes: self.fetch(idx, META_LIMIT).await?,
            foreign_keys: self.fetch(fk, META_LIMIT).await?,
        })
    }

    /// CREATE statement of a table / view / routine / trigger.
    pub async fn object_ddl(&self, schema: &str, name: &str, kind: &str) -> Result<String> {
        let k = self.config.kind;
        let r = self.table_ref(schema, name);
        match k {
            DbKind::Mysql => {
                let what = match kind {
                    "view" => "VIEW",
                    "procedure" => "PROCEDURE",
                    "function" => "FUNCTION",
                    "trigger" => "TRIGGER",
                    _ => "TABLE",
                };
                let rs = self.fetch(format!("SHOW CREATE {what} {r}"), 10).await?;
                // The DDL column is "Create Table"/"Create View"/"Create Procedure"/"SQL Original Statement".
                let idx = rs
                    .columns
                    .iter()
                    .position(|c| c.name.starts_with("Create ") || c.name == "SQL Original Statement")
                    .unwrap_or(1);
                Ok(rs.rows.first().and_then(|row| row.get(idx).cloned().flatten()).unwrap_or_default())
            }
            DbKind::Postgres => {
                let l = ql(k, &r);
                let sql = match kind {
                    "view" => format!("SELECT 'CREATE OR REPLACE VIEW ' || {l} || E' AS\\n' || pg_get_viewdef({l}::regclass, true)"),
                    "procedure" | "function" => format!(
                        "SELECT string_agg(pg_get_functiondef(p.oid), E';\\n\\n') FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {} AND p.proname = {}",
                        ql(k, schema), ql(k, name)
                    ),
                    "trigger" => format!(
                        "SELECT string_agg(pg_get_triggerdef(t.oid, true), E';\\n') FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND t.tgname = {}",
                        ql(k, schema), ql(k, name)
                    ),
                    _ => return self.pg_table_ddl(schema, name).await,
                };
                let rs = self.fetch(sql, 10).await?;
                Ok(rs.rows.first().and_then(|r| r.first().cloned().flatten()).unwrap_or_default())
            }
            DbKind::Sqlite => {
                let rs = self
                    .fetch(format!("SELECT sql FROM sqlite_master WHERE name = {}", ql(k, name)), 10)
                    .await?;
                Ok(rs.rows.first().and_then(|r| r.first().cloned().flatten()).unwrap_or_default())
            }
            DbKind::Oracle => self.oracle_ddl(schema, name).await,
            DbKind::Mssql => {
                if matches!(kind, "table" | "") {
                    return self.mssql_table_ddl(schema, name).await;
                }
                let rs = self.fetch(format!("SELECT OBJECT_DEFINITION(OBJECT_ID({}))", ql(k, &r)), 10).await?;
                Ok(rs.rows.first().and_then(|r| r.first().cloned().flatten()).unwrap_or_default())
            }
            DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => bail!("non è una connessione SQL"),
        }
    }

    /// DBMS_METADATA when allowed (own schema or SELECT_CATALOG_ROLE), else the dictionary text.
    async fn oracle_ddl(&self, schema: &str, name: &str) -> Result<String> {
        let k = DbKind::Oracle;
        let (s, n) = (ql(k, schema), ql(k, name));
        let rs = self
            .fetch(
                format!(
                    "SELECT object_type FROM all_objects WHERE owner = {s} AND object_name = {n} \
                     AND object_type IN ('TABLE', 'VIEW', 'MATERIALIZED VIEW', 'PROCEDURE', 'FUNCTION', 'PACKAGE', 'TRIGGER', 'SEQUENCE', 'TYPE', 'SYNONYM') \
                     ORDER BY CASE object_type WHEN 'TABLE' THEN 0 ELSE 1 END"
                ),
                1,
            )
            .await?;
        let Some(ty) = rs.rows.first().and_then(|r| r.first().cloned().flatten()) else { bail!("oggetto {schema}.{name} non trovato") };
        let first = |rs: ResultSet| rs.rows.first().and_then(|r| r.first().cloned().flatten()).unwrap_or_default();
        let meta = format!("SELECT DBMS_METADATA.GET_DDL({}, {n}, {s}) FROM dual", ql(k, &ty.replace(' ', "_")));
        if let Ok(rs) = self.fetch(meta, 1).await {
            return Ok(first(rs).trim().to_string());
        }
        match ty.as_str() {
            "TABLE" => self.rebuilt_table_ddl(schema, name).await,
            "VIEW" => Ok(format!("CREATE OR REPLACE VIEW {} AS\n{}", self.table_ref(schema, name), first(self.fetch(format!("SELECT text FROM all_views WHERE owner = {s} AND view_name = {n}"), 1).await?))),
            _ => {
                let src = self.fetch(format!("SELECT text FROM all_source WHERE owner = {s} AND name = {n} ORDER BY type, line"), 1_000_000).await?;
                let body: String = src.rows.into_iter().filter_map(|r| r.into_iter().next().flatten()).collect();
                Ok(format!("CREATE OR REPLACE {body}"))
            }
        }
    }

    /// SQL Server has no SHOW CREATE TABLE either: rebuild a readable approximation.
    async fn mssql_table_ddl(&self, schema: &str, table: &str) -> Result<String> {
        self.rebuilt_table_ddl(schema, table).await
    }

    /// CREATE TABLE rebuilt from the catalog (SQL Server, Oracle without DBMS_METADATA).
    async fn rebuilt_table_ddl(&self, schema: &str, table: &str) -> Result<String> {
        let k = self.config.kind;
        let r = self.table_ref(schema, table);
        let info = self.describe_table(schema, table).await?;
        let mut lines: Vec<String> = info
            .columns
            .iter()
            .map(|c| {
                let mut l = format!("  {} {}", qi(k, &c.name), c.data_type);
                if c.auto_increment {
                    l.push_str(if k == DbKind::Oracle { " GENERATED BY DEFAULT AS IDENTITY" } else { " IDENTITY" });
                }
                if let Some(d) = c.default.as_deref().map(str::trim).filter(|_| !c.auto_increment) {
                    l.push_str(&format!(" DEFAULT {d}"));
                }
                l.push_str(if c.nullable { " NULL" } else { " NOT NULL" });
                l
            })
            .collect();
        let pk: Vec<String> = info.columns.iter().filter(|c| c.primary_key).map(|c| qi(k, &c.name)).collect();
        if !pk.is_empty() {
            lines.push(format!("  PRIMARY KEY ({})", pk.join(", ")));
        }
        // One row per FK column: group them by constraint.
        let mut fks: Vec<(String, Vec<String>, String)> = vec![];
        for m in info.foreign_keys.maps() {
            let name = s(&m, "constraint").unwrap_or_default();
            let col = qi(k, &s(&m, "column").unwrap_or_default());
            let refs = s(&m, "references").unwrap_or_default();
            match fks.iter_mut().find(|f| f.0 == name) {
                Some(f) => f.1.push(col),
                None => fks.push((name, vec![col], refs)),
            }
        }
        for (name, cols, refs) in fks {
            lines.push(format!("  CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {refs}", qi(k, &name), cols.join(", ")));
        }
        let mut ddl = format!("CREATE TABLE {r} (\n{}\n);", lines.join(",\n"));
        for m in info.indexes.maps() {
            let unique = s(&m, "unique").unwrap_or_default();
            if unique == "PRIMARY KEY" {
                continue;
            }
            let kind = if unique == "UNIQUE" { "UNIQUE " } else { "" };
            ddl.push_str(&format!(
                "\nCREATE {kind}INDEX {} ON {r} ({});",
                qi(k, &s(&m, "index").unwrap_or_default()),
                s(&m, "columns").unwrap_or_default()
            ));
        }
        Ok(ddl)
    }

    /// Postgres has no SHOW CREATE TABLE: rebuild a readable approximation.
    async fn pg_table_ddl(&self, schema: &str, table: &str) -> Result<String> {
        let k = DbKind::Postgres;
        let info = self.describe_table(schema, table).await?;
        let mut lines: Vec<String> = info
            .columns
            .iter()
            .map(|c| {
                let mut l = format!("  {} {}", qi(k, &c.name), c.data_type);
                if !c.nullable {
                    l.push_str(" NOT NULL");
                }
                if let Some(d) = &c.default {
                    l.push_str(&format!(" DEFAULT {d}"));
                }
                l
            })
            .collect();
        let pk: Vec<String> = info.columns.iter().filter(|c| c.primary_key).map(|c| qi(k, &c.name)).collect();
        if !pk.is_empty() {
            lines.push(format!("  PRIMARY KEY ({})", pk.join(", ")));
        }
        for m in info.foreign_keys.maps() {
            lines.push(format!(
                "  CONSTRAINT {} {}",
                qi(k, &s(&m, "constraint").unwrap_or_default()),
                s(&m, "definition").unwrap_or_default()
            ));
        }
        let mut ddl = format!("CREATE TABLE {} (\n{}\n);", self.table_ref(schema, table), lines.join(",\n"));
        for m in info.indexes.maps() {
            let def = s(&m, "definition").unwrap_or_default();
            if !def.is_empty() && !s(&m, "index").unwrap_or_default().ends_with("_pkey") {
                ddl.push_str(&format!("\n{def};"));
            }
        }
        Ok(ddl)
    }

    pub fn browse_sql(&self, schema: &str, table: &str, o: &BrowseOptions) -> String {
        self.browse_sql_list(schema, table, o, "*")
    }

    fn browse_sql_list(&self, schema: &str, table: &str, o: &BrowseOptions, list: &str) -> String {
        let k = self.config.kind;
        let mut sql = format!("SELECT {list} FROM {}", self.table_ref(schema, table));
        if let Some(f) = o.filter.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
            sql.push_str(&format!(" WHERE {f}"));
        }
        if let Some(col) = o.order_by.as_deref().filter(|c| !c.is_empty()) {
            sql.push_str(&format!(" ORDER BY {} {}", qi(k, col), if o.order_desc { "DESC" } else { "ASC" }));
        }
        let (limit, offset) = (o.limit.unwrap_or(200).min(10_000), o.offset.unwrap_or(0));
        match k {
            DbKind::Oracle => sql.push_str(&format!(" OFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY")),
            DbKind::Mssql => {
                // OFFSET/FETCH requires an ORDER BY.
                if o.order_by.as_deref().is_none_or(str::is_empty) {
                    sql.push_str(" ORDER BY (SELECT NULL)");
                }
                sql.push_str(&format!(" OFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY"));
            }
            DbKind::Mysql | DbKind::Postgres | DbKind::Sqlite | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => sql.push_str(&format!(" LIMIT {limit} OFFSET {offset}")),
        }
        sql
    }

    pub async fn browse_table(&self, schema: &str, table: &str, o: &BrowseOptions) -> Result<BrowseResult> {
        let list = match self.config.kind {
            DbKind::Oracle => select_list(DbKind::Oracle, &self.columns(schema, table).await?),
            _ => "*".to_string(),
        };
        let sql = self.browse_sql_list(schema, table, o, &list);
        let mut result = self.fetch(sql.clone(), 10_001).await?;
        // Empty result: columns come from the table definition.
        if result.columns.is_empty() {
            result.columns = self
                .columns(schema, table)
                .await?
                .into_iter()
                .map(|c| super::sql::ColumnMeta { name: c.name, type_name: c.data_type })
                .collect();
        }
        Ok(BrowseResult { sql, result })
    }

    pub async fn count_rows(&self, schema: &str, table: &str, filter: Option<&str>) -> Result<String> {
        let count = if self.config.kind == DbKind::Mssql { "COUNT_BIG(*)" } else { "COUNT(*)" };
        let mut sql = format!("SELECT {count} AS n FROM {}", self.table_ref(schema, table));
        if let Some(f) = filter.map(str::trim).filter(|f| !f.is_empty()) {
            sql.push_str(&format!(" WHERE {f}"));
        }
        let rs = self.fetch(sql, 1).await?;
        Ok(rs.rows.first().and_then(|r| r.first().cloned().flatten()).unwrap_or_default())
    }

    pub async fn list_users(&self) -> Result<ResultSet> {
        if self.config.kind == DbKind::Mysql {
            // MySQL 5.7+/8; MariaDB 10.4+ keeps lock/expiry in mysql.global_priv; then the bare minimum.
            let tries = [
                "SELECT User AS user, Host AS host, plugin, account_locked, password_expired, password_last_changed FROM mysql.user ORDER BY User, Host",
                "SELECT User AS user, Host AS host, JSON_VALUE(Priv, '$.plugin') AS plugin, IF(JSON_VALUE(Priv, '$.account_locked') = 'true', 'Y', 'N') AS account_locked, \
                 IF(JSON_VALUE(Priv, '$.password_last_changed') = '0', 'Y', 'N') AS password_expired FROM mysql.global_priv ORDER BY User, Host",
                "SELECT User AS user, Host AS host FROM mysql.user ORDER BY User, Host",
            ];
            let mut last = None;
            for sql in tries {
                match self.fetch(sql.to_string(), META_LIMIT).await {
                    Ok(rs) => return Ok(rs),
                    Err(e) => last = Some(e),
                }
            }
            return Err(last.unwrap());
        }
        let sql = match self.config.kind {
            DbKind::Postgres => "SELECT rolname AS role, rolsuper AS superuser, rolcanlogin AS can_login, rolcreatedb AS create_db, rolcreaterole AS create_role, rolreplication AS replication, rolconnlimit AS conn_limit, rolvaliduntil AS valid_until FROM pg_roles WHERE rolname NOT LIKE 'pg\\_%' ORDER BY rolname",
            DbKind::Mysql | DbKind::Sqlite | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed | DbKind::Mssql | DbKind::Oracle => bail!("utenti non disponibili per questo tipo di DB"),
        };
        self.fetch(sql.to_string(), META_LIMIT).await
    }

    pub async fn user_grants(&self, user: &str, host: &str) -> Result<ResultSet> {
        let k = self.config.kind;
        let sql = match k {
            DbKind::Mysql => format!("SHOW GRANTS FOR {}@{}", ql(k, user), ql(k, host)),
            DbKind::Postgres => format!(
                "SELECT table_schema, table_name, string_agg(privilege_type, ', ' ORDER BY privilege_type) AS privileges FROM information_schema.role_table_grants WHERE grantee = {} GROUP BY 1, 2 ORDER BY 1, 2",
                ql(k, user)
            ),
            DbKind::Sqlite | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed | DbKind::Mssql | DbKind::Oracle => bail!("non supportato"),
        };
        self.fetch(sql, META_LIMIT).await
    }

    pub async fn list_processes(&self) -> Result<ResultSet> {
        let sql = match self.config.kind {
            DbKind::Mysql => "SHOW FULL PROCESSLIST",
            DbKind::Postgres => "SELECT pid, usename AS user, datname AS database, client_addr, state, now() - query_start AS duration, wait_event, query FROM pg_stat_activity WHERE pid <> pg_backend_pid() AND backend_type = 'client backend' ORDER BY query_start",
            // Without VIEW SERVER STATE only the own sessions are visible.
            DbKind::Mssql => "SELECT s.session_id AS spid, s.login_name AS [user], DB_NAME(s.database_id) AS [database], s.host_name AS host, s.program_name AS program, \
                 s.status, r.command, DATEDIFF(SECOND, r.start_time, GETDATE()) AS seconds, r.wait_type, t.text AS query \
                 FROM sys.dm_exec_sessions s LEFT JOIN sys.dm_exec_requests r ON r.session_id = s.session_id OUTER APPLY sys.dm_exec_sql_text(r.sql_handle) t \
                 WHERE s.is_user_process = 1 AND s.session_id <> @@SPID ORDER BY s.session_id",
            // Needs SELECT on V$SESSION (SELECT_CATALOG_ROLE).
            DbKind::Oracle => "SELECT sid, serial# AS serial, username AS \"user\", machine, program, status, sql_id, last_call_et AS seconds, event \
                 FROM v$session WHERE type = 'USER' AND sid <> SYS_CONTEXT('USERENV', 'SID') ORDER BY sid",
            DbKind::Sqlite | DbKind::Redis | DbKind::Sftp | DbKind::S3 | DbKind::Mqtt | DbKind::Influx | DbKind::Rdp | DbKind::Vnc | DbKind::NodeRed => bail!("non supportato"),
        };
        self.fetch(sql.to_string(), META_LIMIT).await
    }
}

/// SELECT list for a whole table: "*", except Oracle tables with XMLTYPE columns, which the
/// driver cannot read (they are serialized as text).
pub fn select_list(k: DbKind, cols: &[ColumnInfo]) -> String {
    if k != DbKind::Oracle || !cols.iter().any(|c| c.data_type.eq_ignore_ascii_case("XMLTYPE")) {
        return "*".into();
    }
    cols.iter()
        .map(|c| {
            let q = qi(k, &c.name);
            if c.data_type.eq_ignore_ascii_case("XMLTYPE") { format!("XMLSERIALIZE(CONTENT {q} AS CLOB NO INDENT) AS {q}") } else { q }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn kind_order(k: &str) -> u8 {
    match k {
        "table" => 0,
        "view" => 1,
        "procedure" => 2,
        "function" => 3,
        _ => 4,
    }
}
