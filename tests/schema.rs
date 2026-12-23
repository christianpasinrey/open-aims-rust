use std::collections::BTreeMap;

use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Map, Value};

/// Same exclusions as `tools/reference/schema.php` and `tools/copy-data.sh` (keep in sync), plus the harness's own bookkeeping table.
fn is_excluded(table: &str) -> bool {
    [
        "migrations",
        "sessions",
        "job_batches",
        "job_batch_jobs",
        "failed_jobs",
        "refreshed_database",
    ]
    .contains(&table)
        || table.starts_with("cache")
        || table.starts_with("jobs")
        || table.starts_with("oauth_")
}

#[derive(db::FromRow)]
struct ColumnRow {
    table_name: String,
    name: String,
    column_type: String,
    is_nullable: String,
    column_default: Option<String>,
    extra: String,
}

#[derive(db::FromRow)]
struct IndexRow {
    table_name: String,
    name: String,
    non_unique: i64,
    column_name: String,
}

#[derive(db::FromRow)]
struct ForeignKeyRow {
    table_name: String,
    name: String,
    column_name: String,
    references_table: String,
    references_column: String,
    on_update: String,
    on_delete: String,
}

#[laravel::test]
async fn schema_matches_the_php_reference(_app: Application) -> laravel::Result<()> {
    let mut expected: Map<String, Value> =
        serde_json::from_str(include_str!("fixtures/php/schema.json")).expect("valid schema.json");
    // The tables this application adds to PHP's, and those it adds columns to (`teams`, `issue_resources`), whole.
    let ours: Map<String, Value> =
        serde_json::from_str(include_str!("fixtures/schema-additions.json")).expect("valid schema-additions.json");
    expected.extend(ours);
    let actual = dump_schema().await?;

    let mut differences = Vec::new();
    for (table, definition) in &expected {
        match actual.get(table) {
            None => differences.push(format!("table {table}: missing")),
            Some(found) => differences.extend(table_differences(table, definition, found)),
        }
    }
    for table in actual.keys().filter(|table| !expected.contains_key(*table)) {
        differences.push(format!("table {table}: extra"));
    }

    assert!(
        differences.is_empty(),
        "schema differs from the PHP reference:\n{}",
        differences.join("\n")
    );
    Ok(())
}

/// Each column, index or foreign key of `table` that is missing, extra, different or out of order.
fn table_differences(table: &str, want: &Value, have: &Value) -> Vec<String> {
    let mut differences = Vec::new();
    for section in ["columns", "indexes", "foreign_keys"] {
        let wanted = want[section].as_array().expect("array");
        let found = have[section].as_array().expect("array");
        let before = differences.len();
        let named = |list: &[Value], name: &str| list.iter().find(|item| item["name"] == name).cloned();

        for item in wanted {
            let name = item["name"].as_str().expect("name");
            match named(found, name) {
                None => differences.push(format!("table {table}: {section} {name} missing (want {item})")),
                Some(other) if &other != item => differences.push(format!(
                    "table {table}: {section} {name} differs: want {item}, have {other}"
                )),
                Some(_) => {}
            }
        }
        for item in found {
            let name = item["name"].as_str().expect("name");
            if named(wanted, name).is_none() {
                differences.push(format!("table {table}: {section} {name} extra ({item})"));
            }
        }
        if differences.len() == before && wanted != found {
            differences.push(format!("table {table}: {section} order differs"));
        }
    }
    differences
}

/// The test database's schema in the shape of `tests/fixtures/php/schema.json`, read with the
/// same `information_schema` queries and ordering as `tools/reference/schema.php`.
async fn dump_schema() -> laravel::Result<BTreeMap<String, Value>> {
    let mut tables: BTreeMap<String, Value> = BTreeMap::new();

    let tables_found = db::query!(
        "SELECT CAST(TABLE_NAME AS CHAR) FROM information_schema.TABLES
         WHERE TABLE_SCHEMA = DATABASE() AND TABLE_TYPE = 'BASE TABLE'"
    )
    .select_as::<String>()
    .await?;
    for table in tables_found.into_iter().filter(|table| !is_excluded(table)) {
        tables.insert(
            table,
            serde_json::json!({ "columns": [], "indexes": [], "foreign_keys": [] }),
        );
    }

    let columns = db::query!(
        "SELECT CAST(TABLE_NAME AS CHAR) AS table_name, CAST(COLUMN_NAME AS CHAR) AS name,
                CAST(COLUMN_TYPE AS CHAR) AS column_type, CAST(IS_NULLABLE AS CHAR) AS is_nullable,
                CAST(COLUMN_DEFAULT AS CHAR) AS column_default, CAST(EXTRA AS CHAR) AS extra
         FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE()
         ORDER BY TABLE_NAME, ORDINAL_POSITION"
    )
    .select_as::<ColumnRow>()
    .await?;
    for column in columns {
        if let Some(table) = tables.get_mut(&column.table_name) {
            section(table, "columns").push(serde_json::json!({
                "name": column.name,
                "type": column.column_type,
                "nullable": column.is_nullable == "YES",
                "default": column.column_default,
                "extra": column.extra,
            }));
        }
    }

    let indexes = db::query!(
        "SELECT CAST(TABLE_NAME AS CHAR) AS table_name, CAST(INDEX_NAME AS CHAR) AS name,
                CAST(NON_UNIQUE AS SIGNED) AS non_unique, CAST(COLUMN_NAME AS CHAR) AS column_name
         FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = DATABASE()
         ORDER BY TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX"
    )
    .select_as::<IndexRow>()
    .await?;
    for index in indexes {
        if let Some(table) = tables.get_mut(&index.table_name) {
            push_grouped(
                section(table, "indexes"),
                &index.name,
                index.column_name,
                "columns",
                || serde_json::json!({ "name": index.name, "unique": index.non_unique == 0, "columns": [] }),
            );
        }
    }

    let foreign_keys = db::query!(
        "SELECT CAST(k.TABLE_NAME AS CHAR) AS table_name, CAST(k.CONSTRAINT_NAME AS CHAR) AS name,
                CAST(k.COLUMN_NAME AS CHAR) AS column_name,
                CAST(k.REFERENCED_TABLE_NAME AS CHAR) AS references_table,
                CAST(k.REFERENCED_COLUMN_NAME AS CHAR) AS references_column,
                CAST(r.UPDATE_RULE AS CHAR) AS on_update, CAST(r.DELETE_RULE AS CHAR) AS on_delete
         FROM information_schema.KEY_COLUMN_USAGE k
         JOIN information_schema.REFERENTIAL_CONSTRAINTS r
           ON r.CONSTRAINT_SCHEMA = k.CONSTRAINT_SCHEMA AND r.CONSTRAINT_NAME = k.CONSTRAINT_NAME
          AND r.TABLE_NAME = k.TABLE_NAME
         WHERE k.TABLE_SCHEMA = DATABASE() AND k.REFERENCED_TABLE_NAME IS NOT NULL
         ORDER BY k.TABLE_NAME, k.CONSTRAINT_NAME, k.ORDINAL_POSITION"
    )
    .select_as::<ForeignKeyRow>()
    .await?;
    for key in foreign_keys {
        if let Some(table) = tables.get_mut(&key.table_name) {
            let list = section(table, "foreign_keys");
            push_grouped(list, &key.name, key.column_name, "columns", || {
                serde_json::json!({
                    "name": key.name,
                    "columns": [],
                    "references_table": key.references_table,
                    "references_columns": [],
                    "on_update": key.on_update,
                    "on_delete": key.on_delete,
                })
            });
            let entry = list.last_mut().expect("just pushed");
            entry["references_columns"]
                .as_array_mut()
                .expect("array")
                .push(key.references_column.into());
        }
    }

    Ok(tables)
}

fn section<'a>(table: &'a mut Value, name: &str) -> &'a mut Vec<Value> {
    table[name].as_array_mut().expect("section is an array")
}

/// Append `value` to the `field` array of the entry named `name`, starting that entry when the
/// rows (ordered by name) reach a new one.
fn push_grouped(list: &mut Vec<Value>, name: &str, value: String, field: &str, start: impl FnOnce() -> Value) {
    if list.last().and_then(|entry| entry["name"].as_str()) != Some(name) {
        list.push(start());
    }
    let entry = list.last_mut().expect("entry exists");
    entry[field].as_array_mut().expect("array").push(value.into());
}
