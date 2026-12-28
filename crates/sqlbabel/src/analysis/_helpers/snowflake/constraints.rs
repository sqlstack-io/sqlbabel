//! Named keys on standard Snowflake tables describe columns without enforcing uniqueness.

use std::collections::BTreeMap;

use crate::analysis::_helpers::snowflake::conversion::script_identifier;
use crate::analysis::constants::{INTEGER_DIGITS, STAGE_SCHEMA, TERMINATOR};

fn integer(text: &str) -> Option<&str> {
    (!text.is_empty() && text.len() <= INTEGER_DIGITS && text.bytes().all(|c| c.is_ascii_digit()))
        .then_some(text)
}

pub(crate) fn declared_keys_setup() -> String {
    format!(
        "CREATE SCHEMA {STAGE_SCHEMA}; CREATE TABLE {STAGE_SCHEMA}.declared_keys (table_name VARCHAR, constraint_name VARCHAR, column_name VARCHAR, constraint_type VARCHAR, enforced VARCHAR)"
    )
}

pub(crate) fn constraint_probe(table: &str, names: &[String]) -> String {
    let table = table.replace('\'', "''").to_ascii_uppercase();
    let mut selected: Vec<String> = Vec::new();
    for name in names {
        selected.push(format!(
            "'{}'",
            name.replace('\'', "''").to_ascii_uppercase()
        ));
    }
    let names = selected.join(", ");
    format!(
        "SELECT lower(constraint_name) AS name, constraint_type, enforced FROM {STAGE_SCHEMA}.declared_keys WHERE table_name = '{table}' AND constraint_name IN ({names}) ORDER BY 1"
    )
}

/// Keep key declarations outside the user's schema so they never appear as user tables.
pub(crate) fn constraint_script(words: &[&str], count: usize) -> Option<Vec<String>> {
    let mut columns: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut keys: BTreeMap<&str, &str> = BTreeMap::new();
    let mut statements: Vec<String> = Vec::new();
    let catalog = format!("{STAGE_SCHEMA}.declared_keys");
    for step in words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR)
    {
        let mut declaration = None;
        let mut sql = match step {
            ["CREATE", "TABLE", table, "(", a, "INT", rest @ ..] => {
                let table = script_identifier(table)?;
                let a = script_identifier(a)?;
                let b = match rest {
                    [",", b, "INT", ")"] => b,
                    ["CONSTRAINT", key, "PRIMARY", "KEY", ",", b, "INT", ")"] => {
                        declaration = Some((table, key, a, "PRIMARY KEY"));
                        b
                    }
                    [
                        ",",
                        b,
                        "INT",
                        ",",
                        "CONSTRAINT",
                        key,
                        "PRIMARY",
                        "KEY",
                        "(",
                        col,
                        ")",
                        ")",
                    ] => {
                        declaration = Some((table, key, *col, "PRIMARY KEY"));
                        b
                    }
                    _ => return None,
                };
                let b = script_identifier(b)?;
                if a == b || columns.insert(table, vec![a, b]).is_some() {
                    return None;
                }
                format!("CREATE TABLE \"{table}\" (\"{a}\" DECIMAL(38,0), \"{b}\" DECIMAL(38,0))")
            }
            [
                "ALTER",
                "TABLE",
                table,
                "ADD",
                "COLUMN",
                col,
                "INT",
                "CONSTRAINT",
                key,
                "UNIQUE",
            ] => {
                let fields = columns.get_mut(table)?;
                if fields.contains(col) {
                    return None;
                }
                let col = script_identifier(col)?;
                fields.push(col);
                declaration = Some((*table, key, col, "UNIQUE"));
                format!("ALTER TABLE \"{table}\" ADD COLUMN \"{col}\" DECIMAL(38,0)")
            }
            [
                "ALTER",
                "TABLE",
                table,
                "ADD",
                "CONSTRAINT",
                key,
                "PRIMARY",
                "KEY",
                "(",
                col,
                ")",
            ] => {
                declaration = Some((*table, key, *col, "PRIMARY KEY"));
                String::new()
            }
            ["ALTER", "TABLE", table, "DROP", "CONSTRAINT", key] if keys.remove(table)? == *key => {
                format!("DELETE FROM {catalog} WHERE table_name = '{table}'")
            }
            ["INSERT", "INTO", table, "SELECT", "*", "FROM", source]
                if columns.get(table)?.len() == columns.get(source)?.len() =>
            {
                format!("INSERT INTO \"{table}\" SELECT * FROM \"{source}\"")
            }
            ["INSERT", "INTO", table, "VALUES", "(", id, ",", rest @ ..]
                if matches!(columns.get(table)?.as_slice(), [_, _]) =>
            {
                let value = match rest {
                    ["NULL", ")"] => "NULL".to_owned(),
                    ["-", n, ")"] => format!("-{}", integer(n)?),
                    [n, ")"] => integer(n)?.to_owned(),
                    _ => return None,
                };
                format!("INSERT INTO \"{table}\" VALUES ({}, {value})", integer(id)?)
            }
            ["UPDATE", table, "SET", col, "=", value, "WHERE", id, "=", n]
                if columns.get(table)?.contains(col) && columns.get(table)?.contains(id) =>
            {
                format!(
                    "UPDATE \"{table}\" SET \"{col}\" = {} WHERE \"{id}\" = {}",
                    integer(value)?,
                    integer(n)?
                )
            }
            _ => return None,
        };
        if let Some((table, key, col, kind)) = declaration {
            let key = script_identifier(key)?;
            if !columns.get(table)?.contains(&col) || keys.insert(table, key).is_some() {
                return None;
            }
            if !sql.is_empty() {
                sql.push_str("; ");
            }
            sql.push_str(&format!(
                "INSERT INTO {catalog} VALUES ('{table}', '{key}', '{col}', '{kind}', 'NO')"
            ));
        }
        if step.contains(&"CONSTRAINT") {
            sql = format!("BEGIN TRANSACTION; {sql}; COMMIT");
        }
        statements.push(sql);
    }
    let first = statements.first_mut()?;
    *first = format!("{}; {first}", declared_keys_setup());
    (statements.len() == count).then_some(statements)
}
