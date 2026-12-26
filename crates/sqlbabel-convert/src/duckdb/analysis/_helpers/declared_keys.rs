//! Turn the reader's private record of declared primary keys into Databricks informational primary keys over the same closed tables. Databricks keeps constraint names in lower case and drops one only by that name.

use std::collections::{BTreeMap, BTreeSet};

use crate::duckdb::analysis::_helpers::catalogue::fields;
use crate::duckdb::conversion::models::ConvertedEffect;

/// The reader's private record of declared keys, created with its schema.
pub(super) const KEYS: &str = "CREATE SCHEMA _sqlbabel; CREATE TABLE _sqlbabel.declared_keys (table_name VARCHAR, constraint_name VARCHAR, column_name VARCHAR, constraint_type VARCHAR, enforced VARCHAR)";
const COLUMNS: [&str; 2] = ["ID", "UNITS"];
const NULL: &str = "NULL";
const CONSTRAINTS: &str = "constraints";
const PAIR: &str =
    r#"CREATE TABLE "([A-Z][A-Z_]*)" \("ID" DECIMAL\(38,0\), "UNITS" DECIMAL\(38,0\)\)"#;
const KEY: &str = r"INSERT INTO _sqlbabel\.declared_keys VALUES \('([A-Z][A-Z_]*)', '([A-Z][A-Z_]*)', '(ID|UNITS)', 'PRIMARY KEY', 'NO'\)";

/// A table of the closed script: whether each column ever holds NULL, and its declared key's name and column.
#[derive(Clone, Default)]
struct Table {
    nulls: BTreeSet<&'static str>,
    key: Option<(String, &'static str)>,
}

/// One step of the script before it is written, so that a key column can be declared NOT NULL from the start.
enum Step {
    Create(String),
    Keyed(String, String, &'static str),
    Insert(String, [String; 2]),
    Copy(String, String),
    AddKey(String, String, &'static str),
    DropKeys(String),
}

fn column(name: &str) -> Option<&'static str> {
    COLUMNS.into_iter().find(|c| *c == name)
}

fn transaction(sql: &str) -> Option<&str> {
    sql.strip_prefix("BEGIN TRANSACTION; ")?
        .strip_suffix("; COMMIT")
}

fn parse(sql: &str) -> Option<Step> {
    if let Some([table]) = fields(sql, PAIR) {
        return Some(Step::Create(table.to_owned()));
    }
    if let Some([table, a, b]) = fields(
        sql,
        r#"INSERT INTO "([A-Z][A-Z_]*)" VALUES \((-?[0-9]{1,10}|NULL), (-?[0-9]{1,10}|NULL)\)"#,
    ) {
        return Some(Step::Insert(table.to_owned(), [a.to_owned(), b.to_owned()]));
    }
    if let Some([to, from]) = fields(
        sql,
        r#"INSERT INTO "([A-Z][A-Z_]*)" SELECT \* FROM "([A-Z][A-Z_]*)""#,
    ) {
        return Some(Step::Copy(to.to_owned(), from.to_owned()));
    }
    let body = transaction(sql)?;
    if let Some([table]) = fields(
        body,
        r"DELETE FROM _sqlbabel\.declared_keys WHERE table_name = '([A-Z][A-Z_]*)'",
    ) {
        return Some(Step::DropKeys(table.to_owned()));
    }
    if let Some([table, name, key]) = fields(body, KEY) {
        return Some(Step::AddKey(
            table.to_owned(),
            name.to_owned(),
            column(key)?,
        ));
    }
    let (create, insert) = body.split_once("; ")?;
    let [table] = fields(create, PAIR)?;
    let [keyed, name, key] = fields(insert, KEY)?;
    if keyed != table {
        return None;
    }
    Some(Step::Keyed(table.to_owned(), name.to_owned(), column(key)?))
}

/// Apply `step` to the tables and write it for Databricks, declaring the columns in `keyed` NOT NULL.
fn apply(
    mut tables: BTreeMap<String, Table>,
    step: &Step,
    keyed: &BTreeSet<(String, &'static str)>,
) -> Option<(BTreeMap<String, Table>, String)> {
    let create = |table: &str, key: Option<(&str, &str)>| {
        let columns = COLUMNS
            .map(|c| {
                let null = if keyed.contains(&(table.to_owned(), c)) {
                    " NOT NULL"
                } else {
                    ""
                };
                format!("`{c}` DECIMAL(38,0){null}")
            })
            .join(", ");
        let constraint = key
            .map(|(name, c)| {
                format!(
                    ", CONSTRAINT `{}` PRIMARY KEY (`{c}`)",
                    name.to_ascii_lowercase()
                )
            })
            .unwrap_or_default();
        format!("CREATE TABLE `{table}` ({columns}{constraint}) USING DELTA")
    };
    let sql = match step {
        Step::Create(table) => {
            if tables.insert(table.clone(), Table::default()).is_some() {
                return None;
            }
            Some(create(table, None))
        }
        Step::Keyed(table, name, key) => {
            let entry = Table {
                key: Some((name.clone(), *key)),
                ..Table::default()
            };
            if tables.insert(table.clone(), entry).is_some() {
                return None;
            }
            Some(create(table, Some((name, key))))
        }
        Step::Insert(table, values) => {
            let entry = tables.get_mut(table)?;
            for (c, value) in COLUMNS.into_iter().zip(values) {
                if value == NULL {
                    entry.nulls.insert(c);
                }
            }
            Some(format!(
                "INSERT INTO `{table}` VALUES ({}, {})",
                values[0], values[1]
            ))
        }
        Step::Copy(to, from) => {
            let nulls = tables.get(from)?.nulls.clone();
            if to == from {
                return None;
            }
            tables.get_mut(to)?.nulls.extend(nulls);
            Some(format!("INSERT INTO `{to}` SELECT * FROM `{from}`"))
        }
        Step::AddKey(table, name, key) => {
            let entry = tables.get_mut(table)?;
            if entry.key.is_some() {
                return None;
            }
            entry.key = Some((name.clone(), *key));
            Some(format!(
                "ALTER TABLE `{table}` ADD CONSTRAINT `{}` PRIMARY KEY (`{key}`)",
                name.to_ascii_lowercase()
            ))
        }
        Step::DropKeys(table) => {
            let (name, _) = tables.get_mut(table)?.key.take()?;
            Some(format!(
                "ALTER TABLE `{table}` DROP CONSTRAINT `{}`",
                name.to_ascii_lowercase()
            ))
        }
    }?;
    Some((tables, sql))
}

fn read(tables: &BTreeMap<String, Table>, kind: &str, name: &str) -> Option<String> {
    match kind {
        "table" => {
            let table = name.to_ascii_uppercase();
            tables.get(&table)?;
            Some(format!("SELECT * FROM `{table}`"))
        }
        "tables" if name.is_empty() => Some(super::inventory::INVENTORY.to_owned()),
        "constraints" => {
            let [table, key] = fields(name, "([a-z][a-z_]*),([a-z][a-z_]*)")?;
            Some(format!(
                "SELECT lower(constraint_name) AS `NAME`, constraint_type AS `CONSTRAINT_TYPE`, enforced AS `ENFORCED` FROM information_schema.table_constraints WHERE table_catalog = current_catalog() AND table_schema = current_schema() AND lower(table_name) = '{table}' AND lower(constraint_name) IN ('{key}') ORDER BY 1"
            ))
        }
        _ => None,
    }
}

/// Convert a closed script whose only catalogue is declared primary keys, or `None` when a key column could hold NULL, a key is not a primary key on one column, or a step falls outside the script's shapes.
pub(super) fn declared_keys(
    setup: &[String],
    statements: &[String],
    probes: &[(&str, &str)],
) -> Option<ConvertedEffect> {
    let [first, rest @ ..] = setup else {
        return None;
    };
    let initial = first.strip_prefix(KEYS)?.strip_prefix("; ")?;
    if statements.is_empty() || !probes.iter().any(|&(kind, _)| kind == CONSTRAINTS) {
        return None;
    }
    let setup_steps: Vec<Step> = std::iter::once(initial)
        .chain(rest.iter().map(String::as_str))
        .map(parse)
        .collect::<Option<_>>()?;
    let statement_steps: Vec<Step> = statements
        .iter()
        .map(|sql| parse(sql))
        .collect::<Option<_>>()?;
    let keyed: BTreeSet<(String, &'static str)> = setup_steps
        .iter()
        .chain(&statement_steps)
        .filter_map(|step| match step {
            Step::Keyed(table, _, key) | Step::AddKey(table, _, key) => Some((table.clone(), *key)),
            _ => None,
        })
        .collect();
    let mut tables: BTreeMap<String, Table> = BTreeMap::new();
    let mut written: Vec<String> = Vec::new();
    for step in &setup_steps {
        let (next, sql) = apply(tables, step, &keyed)?;
        tables = next;
        written.push(sql);
    }
    let reads: Vec<String> = probes
        .iter()
        .map(|&(kind, name)| read(&tables, kind, name))
        .collect::<Option<_>>()?;
    let mut output: Vec<String> = Vec::new();
    for step in &statement_steps {
        let (next, sql) = apply(tables, step, &keyed)?;
        tables = next;
        output.push(sql);
    }
    for &(kind, name) in probes {
        read(&tables, kind, name)?;
    }
    if keyed
        .iter()
        .any(|(table, key)| tables.get(table).is_none_or(|t| t.nulls.contains(key)))
    {
        return None;
    }
    Some(ConvertedEffect {
        setup: written,
        statements: output,
        probes: reads,
        provenance: Default::default(),
    })
}
