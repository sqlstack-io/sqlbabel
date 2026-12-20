//! Closed table scripts for isolated DuckDB sessions.

use crate::analysis::_helpers::snowflake_conversion::{script_identifier, script_words};
use crate::analysis::_helpers::snowflake_models::{
    dynamic_script, insert_pairs, lifecycle_script, masked_read, relation_script,
};
use crate::analysis::constants::TERMINATOR;

pub(crate) fn managed_script(
    sql: &str,
    count: usize,
    ignore_case: bool,
) -> Option<(Vec<String>, Vec<String>)> {
    let tokens = script_words(sql)?;
    let words = tokens.iter().map(String::as_str).collect::<Vec<_>>();
    if words.starts_with(&["CREATE", "MASKING", "POLICY"]) {
        return masked_read(&words, count);
    }
    if ignore_case && words.contains(&"->>") {
        return None;
    }
    if words.starts_with(&["CREATE", "HYBRID", "TABLE"]) {
        return hybrid_script(&words, count);
    }
    if words.starts_with(&["CREATE", "TABLE"]) && words.contains(&"MATERIALIZED") {
        return materialized_script(&words, count);
    }
    if words.contains(&"PRIMARY") {
        return relation_script(&words, count);
    }
    if words.contains(&"POLICY_REFERENCES") {
        return lifecycle_script(&words, count);
    }
    let mut notes: Vec<String> = Vec::new();
    if words.contains(&"INITIALIZATION_WAREHOUSE")
        || words.contains(&"DATA_RETENTION_TIME_IN_DAYS")
        || words.windows(3).any(|w| w == ["CREATE", "OR", "ALTER"])
    {
        notes.push("Use a fresh database. CREATE OR ALTER only creates a new snapshot. DuckDB has no initialization warehouse or retention policy. An immediate DROP and UNDROP pair keeps the snapshot in place.".to_owned());
    }
    if words.contains(&"SYSTEM$GET_TAG") {
        notes.push(
            "Only the final direct tag value is returned. No tag or policy is installed in DuckDB."
                .to_owned(),
        );
    }
    if words.contains(&"SWAP") {
        notes.push("Run in a fresh database. The original snapshot and its clone exchange names atomically. Only the original can refresh explicitly.".to_owned());
    }
    if words.contains(&"->>") {
        notes.push("Run the whole script in a fresh database. Metadata reads describe the isolated downstream table. No background scheduler runs in DuckDB.".to_owned());
    }
    dynamic_script(&words, count).map(|sql| (sql, notes))
}

/// A direct view always reads current rows without materializing a stale snapshot.
fn materialized_script(words: &[&str], count: usize) -> Option<(Vec<String>, Vec<String>)> {
    let mut steps = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let [
        "CREATE",
        "TABLE",
        base,
        "(",
        key,
        "INT",
        ",",
        value,
        "INT",
        ")",
    ] = steps.next()?
    else {
        return None;
    };
    let (base, key, value) = (
        script_identifier(base)?,
        script_identifier(key)?,
        script_identifier(value)?,
    );
    if key == value {
        return None;
    }
    let mut output = vec![format!(
        "CREATE TABLE \"{base}\" (\"{key}\" DECIMAL(38,0), \"{value}\" DECIMAL(38,0))"
    )];
    let mut view = None;
    let mut read = false;
    for step in steps {
        output.push(match step {
            ["INSERT", "INTO", id, "VALUES", rows @ ..] if *id == base => insert_pairs(base, rows)?,
            ["CREATE", "MATERIALIZED", "VIEW", id, rest @ ..]
                if view.is_none()
                    && *id != base
                    && rest == ["AS", "SELECT", key, ",", value, "FROM", base] =>
            {
                view = Some(script_identifier(id)?);
                format!("CREATE VIEW \"{id}\" AS SELECT \"{key}\", \"{value}\" FROM \"{base}\"")
            }
            ["SELECT", k, ",", v, "FROM", id, "ORDER", "BY", a, ",", b]
                if Some(*id) == view && *k == key && *v == value && k == a && v == b =>
            {
                read = true;
                format!(
                    "SELECT \"{key}\", \"{value}\" FROM \"{id}\" ORDER BY \"{key}\", \"{value}\""
                )
            }
            _ => return None,
        });
    }
    let notice = "Run in a fresh database. A DuckDB view reads the current rows on every query. It does not store or maintain a materialized result.";
    (read && output.len() == count).then_some((output, vec![notice.to_owned()]))
}

/// Hybrid keys are enforced. LIKE copies an empty constrained schema, unlike CTAS.
fn hybrid_script(words: &[&str], count: usize) -> Option<(Vec<String>, Vec<String>)> {
    let mut steps = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let [
        "CREATE",
        "HYBRID",
        "TABLE",
        base,
        "(",
        key,
        "INT",
        "PRIMARY",
        "KEY",
        ",",
        value,
        "INT",
        ")",
    ] = steps.next()?
    else {
        return None;
    };
    let (base, key, value) = (
        script_identifier(base)?,
        script_identifier(key)?,
        script_identifier(value)?,
    );
    if key == value {
        return None;
    }
    let schema = format!("(\"{key}\" DECIMAL(38,0) PRIMARY KEY, \"{value}\" DECIMAL(38,0))");
    let mut output = vec![format!("CREATE TABLE \"{base}\" {schema}")];
    let mut tables = std::collections::BTreeSet::from([base]);
    let mut index = None;
    let mut read = false;
    for step in steps {
        let sql = match step {
            ["INSERT", "INTO", id, "VALUES", rows @ ..] if tables.contains(id) => {
                insert_pairs(id, rows)?
            }
            ["CREATE", "HYBRID", "TABLE", id, "LIKE", source]
                if *source == base && index.is_none() && tables.insert(script_identifier(id)?) =>
            {
                format!("CREATE TABLE \"{id}\" {schema}")
            }
            ["CREATE", "HYBRID", "TABLE", id, columns @ ..]
                if columns
                    == [
                        "(", key, "INT", "PRIMARY", "KEY", ",", value, "INT", ")", "AS", "SELECT",
                        key, ",", value, "FROM", base,
                    ]
                    && tables.insert(script_identifier(id)?) =>
            {
                format!(
                    "BEGIN TRANSACTION; CREATE TABLE \"{id}\" {schema}; INSERT INTO \"{id}\" SELECT \"{key}\", \"{value}\" FROM \"{base}\"; COMMIT"
                )
            }
            ["CREATE", "INDEX", name, "ON", id, "(", col, ")"]
                if *id == base && *col == value && index.is_none() =>
            {
                index = Some(script_identifier(name)?);
                format!("CREATE INDEX \"{name}\" ON \"{base}\" (\"{value}\")")
            }
            ["DROP", "INDEX", id, ".", name] if *id == base && index == Some(*name) => {
                index = None;
                format!("DROP INDEX \"{name}\"")
            }
            ["SELECT", k, ",", v, "FROM", id, "ORDER", "BY", order]
                if *k == key && *v == value && k == order && tables.contains(id) =>
            {
                read = true;
                format!("SELECT \"{key}\", \"{value}\" FROM \"{id}\" ORDER BY \"{key}\"")
            }
            _ => return None,
        };
        output.push(sql);
    }
    let notice = "Run in a fresh database with one writer. DuckDB enforces the primary key and builds indexes locally. Hybrid storage, row locking and background index builds are not reproduced.";
    (read && output.len() == count).then_some((output, vec![notice.to_owned()]))
}
