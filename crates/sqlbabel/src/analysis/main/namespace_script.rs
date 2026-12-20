//! Session-local databases containing only plain, single-column integer tables.

use crate::analysis::{
    _helpers::snowflake::conversion::{
        create_or_drop_namespace, exchange, namespace_name as name, namespace_source,
        namespace_words, session_names, session_projection,
    },
    _helpers::snowflake::objects::{namespace_tags, populated_restore},
    constants::TERMINATOR,
    types::LocalDatabases,
};
use std::collections::BTreeMap;

/// Never attach a path or infer the contents of an existing namespace.
pub(crate) fn namespace_script(
    sql: &str,
    options: &sqlbabel_convert::snowflake::conversion::models::ConversionOptions,
) -> Option<Vec<String>> {
    if sql.trim_start().get(..6)?.eq_ignore_ascii_case("select") {
        return session_projection(sql, options);
    }
    let upper = namespace_source(sql)?;
    if upper.contains("FROM BACKUP SET") {
        return populated_restore(sql);
    }
    let words = namespace_words(&upper)?;
    if words.contains(&"SYSTEM$GET_TAG") {
        return namespace_tags(sql);
    }
    if words.contains(&"USE") {
        if options.quoted_identifiers_ignore_case && sql.contains('"') {
            return None;
        }
        return session_names(sql.trim().trim_end_matches(';'));
    }
    let mut databases: LocalDatabases = BTreeMap::new();
    let mut output: Vec<String> = Vec::new();
    for statement in words.split(|word| *word == TERMINATOR) {
        match statement {
            ["CREATE", "TRANSIENT", ..] | ["DROP", ..] => {
                (databases, output) = create_or_drop_namespace(databases, output, statement)?;
            }
            ["ALTER", ..] => {
                (databases, output) = alter_namespace(databases, output, statement)?;
            }
            _ => {
                (databases, output) = table_statement(databases, output, statement)?;
            }
        }
    }
    Some(output)
}

/// Rebuild plain tables because DuckDB cannot rename a schema in place.
fn alter_namespace<'a>(
    mut databases: LocalDatabases<'a>,
    mut output: Vec<String>,
    statement: &[&'a str],
) -> Option<(LocalDatabases<'a>, Vec<String>)> {
    match statement {
        ["ALTER", "DATABASE", old, action, prep, new] => {
            let swap;
            (databases, swap) = exchange(databases, (old, new), (action, prep))?;
            let move_db = |a: &str, b: &str| {
                format!(
                    "ATTACH ':memory:' AS \"{b}\"; COPY FROM DATABASE \"{a}\" TO \"{b}\"; DETACH \"{a}\""
                )
            };
            name(new)?;
            if swap {
                output.push(move_db(new, "SQLBABEL_SWAP"));
            }
            output.push(move_db(old, new));
            if swap {
                output.push(move_db("SQLBABEL_SWAP", old));
            }
        }
        [
            "ALTER",
            "SCHEMA",
            db,
            ".",
            old,
            action,
            prep,
            other,
            ".",
            new,
        ] if db == other => {
            let schemas = databases.get_mut(db)?;
            name(new)?;
            let swap;
            (*schemas, swap) = exchange(std::mem::take(schemas), (old, new), (action, prep))?;
            let mut move_schema = |a: &str, b: &str, tables: &BTreeMap<String, String>| {
                output.push(format!("CREATE SCHEMA \"{db}\".\"{b}\""));
                for table in tables.keys() {
                    output.push(format!("CREATE TABLE \"{db}\".\"{b}\".{table} AS SELECT * FROM \"{db}\".\"{a}\".{table}"));
                }
                output.push(format!("DROP SCHEMA \"{db}\".\"{a}\" CASCADE"));
            };
            if swap {
                move_schema(new, "SQLBABEL_SWAP", schemas.get(old)?);
            }
            move_schema(old, new, schemas.get(new)?);
            if swap {
                move_schema("SQLBABEL_SWAP", old, schemas.get(old)?);
            }
        }
        _ => return None,
    }
    Some((databases, output))
}

fn table_statement<'a>(
    mut databases: LocalDatabases<'a>,
    mut output: Vec<String>,
    statement: &[&'a str],
) -> Option<(LocalDatabases<'a>, Vec<String>)> {
    match statement {
        [
            "CREATE",
            "TABLE",
            db,
            ".",
            schema,
            ".",
            table,
            "(",
            column,
            "INT" | "INTEGER",
            ")",
        ] => {
            let tables = databases.get_mut(db)?.get_mut(schema)?;
            let table = name(table)?;
            let column = name(column)?;
            if tables.insert(table.clone(), column.clone()).is_some() {
                return None;
            }
            output.push(format!(
                "CREATE TABLE \"{db}\".\"{schema}\".{table} ({column} DECIMAL(38,0))"
            ));
        }
        [verb, arg, db, ".", schema, ".", table, tail @ ..] => {
            let table = name(table)?;
            let column = databases.get(db)?.get(schema)?.get(&table)?;
            let path = format!("\"{db}\".\"{schema}\".{table}");
            output.push(match (*verb, *arg, tail) {
                ("INSERT", "INTO", ["VALUES", values @ ..]) => {
                    let mut rows: Vec<String> = Vec::new();
                    let mut rest = values;
                    loop {
                        let ["(", n, ")", more @ ..] = rest else {
                            return None;
                        };
                        rows.push(format!("({})", n.parse::<u64>().ok()?));
                        if more.is_empty() {
                            break;
                        }
                        rest = more.strip_prefix(&[","])?;
                    }
                    format!("INSERT INTO {path} VALUES {}", rows.join(", "))
                }
                ("DELETE", "FROM", ["WHERE", key, "=", n]) if name(key)? == *column => format!(
                    "DELETE FROM {path} WHERE {column} = {}",
                    n.parse::<u64>().ok()?
                ),
                _ => return None,
            });
        }
        [
            "SELECT",
            key,
            "FROM",
            db,
            ".",
            schema,
            ".",
            table,
            "ORDER",
            "BY",
            order,
        ] if key == order => {
            let table = name(table)?;
            let column = databases.get(db)?.get(schema)?.get(&table)?;
            if name(key)? != *column {
                return None;
            }
            output.push(format!(
                "SELECT {column} FROM \"{db}\".\"{schema}\".{table} ORDER BY {column}"
            ));
        }
        _ => return None,
    }
    Some((databases, output))
}
