// Tests of the statements for chosen rows: node --experimental-strip-types scripts/tests/sqlbuild.test.ts
import assert from "node:assert/strict";
import { insertSql, keyWhere, tableRef, updateSql } from "../../src/lib/sqlbuild.ts";

// Table reference per dialect.
assert.equal(tableRef("mysql", "db", "t"), "`db`.`t`");
assert.equal(tableRef("mssql", "dbo", "t"), "[dbo].[t]");
assert.equal(tableRef("postgres", "public", "t"), '"public"."t"');
assert.equal(tableRef("sqlite", "main", "t"), '"t"');

// Single key: = for one row, IN for more, numbers bare, strings quoted.
assert.equal(keyWhere("mysql", [{ id: "5" }], { id: "int" }), "`id` = 5");
assert.equal(keyWhere("postgres", [{ id: "1" }, { id: "2" }], { id: "integer" }), '"id" IN (1, 2)');
assert.equal(keyWhere("mssql", [{ code: "a'b" }, { code: "c" }], { code: "nvarchar" }), "[code] IN (N'a''b', N'c')");
assert.equal(keyWhere("mysql", [], {}), "1 = 0");

// Oracle: blocks of 1000.
{
  const keys = Array.from({ length: 1001 }, (_, i) => ({ ID: String(i) }));
  const w = keyWhere("oracle", keys, { ID: "NUMBER" });
  assert.equal(w.split(" OR ").length, 2);
  assert.ok(w.endsWith('"ID" IN (1000)'));
}

// Composite key and NULL.
assert.equal(keyWhere("mysql", [{ a: "1", b: "x" }], { a: "int", b: "varchar" }), "`a` = 1 AND `b` = 'x'");
assert.equal(keyWhere("mysql", [{ a: "1", b: "x" }, { a: "2", b: null }], { a: "int", b: "varchar" }), "(`a` = 1 AND `b` = 'x') OR (`a` = 2 AND `b` IS NULL)");

// INSERT: quoted identifiers, NULL, MySQL backslash escape.
assert.equal(
  insertSql("mysql", "`db`.`t`", ["id", "name"], ["int", "varchar"], [["1", "a\\b"], ["2", null]]),
  "INSERT INTO `db`.`t` (`id`, `name`) VALUES (1, 'a\\\\b');\nINSERT INTO `db`.`t` (`id`, `name`) VALUES (2, NULL);",
);

// UPDATE: the key stays out of SET.
assert.equal(
  updateSql("postgres", '"t"', ["id", "name", "n"], ["integer", "text", "integer"], [["1", "x", null]], [{ id: "1" }], { id: "integer" }),
  `UPDATE "t" SET "name" = 'x', "n" = NULL WHERE "id" = 1;`,
);
// Only key columns: nothing to update.
assert.equal(updateSql("mysql", "`t`", ["id"], ["int"], [["1"]], [{ id: "1" }], { id: "int" }), "");

console.log("sqlbuild: ok");
