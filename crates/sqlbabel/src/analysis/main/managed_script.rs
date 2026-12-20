//! A downstream-only leaf has no automatic refreshes in an isolated script.

use crate::analysis::_helpers::snowflake_conversion::{
    script_comment, script_identifier as name, script_integer, script_words,
};
use crate::analysis::_helpers::snowflake_models::{
    insert_pairs, lifecycle_script, masked_read, projection_snapshots, relation_tags,
};
use crate::analysis::constants::TERMINATOR;

fn base_columns<'a>(statement: &[&'a str]) -> Option<(&'a str, &'a str, &'a str)> {
    let [
        "CREATE",
        "TRANSIENT",
        "TABLE",
        base,
        "(",
        key,
        "INT",
        ",",
        value,
        "INT",
        ")",
    ] = statement
    else {
        return None;
    };
    (key != value).then_some((name(base)?, name(key)?, name(value)?))
}

pub(crate) fn managed_script(sql: &str, count: usize) -> Option<(Vec<String>, Vec<String>)> {
    let tokens = script_words(sql)?;
    let words = tokens.iter().map(String::as_str).collect::<Vec<_>>();
    if words.starts_with(&["CREATE", "MASKING", "POLICY"]) {
        return masked_read(&words, count);
    }
    if matches!(
        words.as_slice(),
        [
            "CREATE",
            "TRANSIENT",
            "TABLE",
            _,
            "AS",
            "SELECT",
            "COLUMN1",
            ..
        ]
    ) {
        return projection_snapshots(&words, count);
    }
    if words.contains(&"SYSTEM$GET_TAG") {
        return relation_tags(&words, count);
    }
    if words.contains(&"POLICY_REFERENCES") {
        return lifecycle_script(&words, count);
    }
    dynamic_script(&words, count).map(|sql| (sql, Vec::new()))
}

fn dynamic_script(words: &[&str], count: usize) -> Option<Vec<String>> {
    let mut statements = words
        .strip_suffix(&[";"])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let (base, key, value) = base_columns(statements.next()?)?;
    let mut output = vec![format!(
        "CREATE TABLE \"{base}\" (\"{key}\" DECIMAL(38,0), \"{value}\" DECIMAL(38,0))"
    )];
    let (mut query, mut leaf, mut copy) = (None, None, None);
    let (mut commented, mut column_comment) = (false, false);
    for statement in statements {
        let next = match statement {
            ["INSERT", "INTO", table, "VALUES", rows @ ..] if *table == base => {
                insert_pairs(base, rows)?
            }
            [
                "CREATE",
                "TRANSIENT",
                "DYNAMIC",
                "TABLE",
                id,
                "TARGET_LAG",
                "=",
                "DOWNSTREAM",
                "WAREHOUSE",
                "=",
                warehouse,
                "REFRESH_MODE",
                "=",
                "FULL",
                "INITIALIZE",
                "=",
                "ON_CREATE",
                "AS",
                "SELECT",
                k,
                ",",
                v,
                "+",
                offset,
                "AS",
                alias,
                "FROM",
                table,
            ] if query.is_none()
                && *id != base
                && *k == key
                && *v == value
                && v == alias
                && *table == base =>
            {
                name(warehouse)?;
                leaf = Some(name(id)?);
                let select = format!(
                    "SELECT \"{key}\", \"{value}\" + {} AS \"{value}\" FROM \"{base}\"",
                    script_integer(offset)?
                );
                let create = format!("CREATE TABLE \"{id}\" AS {select}");
                query = Some(select);
                create
            }
            ["SELECT", k, ",", v, "FROM", id, "ORDER", "BY", order]
                if *k == key && *v == value && k == order && [leaf, copy].contains(&Some(*id)) =>
            {
                format!("SELECT \"{key}\", \"{value}\" FROM \"{id}\" ORDER BY \"{key}\"")
            }
            [
                "CREATE",
                "TRANSIENT",
                "DYNAMIC",
                "TABLE",
                id,
                "CLONE",
                source,
                "TARGET_LAG",
                "=",
                "DOWNSTREAM",
                "WAREHOUSE",
                "=",
                warehouse,
            ] if !commented
                && !column_comment
                && copy.is_none()
                && Some(*source) == leaf
                && source != id
                && *id != base =>
            {
                name(warehouse)?;
                copy = Some(name(id)?);
                format!("CREATE TABLE \"{id}\" AS SELECT * FROM \"{source}\"")
            }
            ["ALTER", "DYNAMIC", "TABLE", id, action @ ..] if Some(*id) == leaf => match action {
                ["REFRESH"] => format!(
                    "BEGIN TRANSACTION; DELETE FROM \"{id}\"; INSERT INTO \"{id}\" {}; COMMIT",
                    query.as_ref()?
                ),
                ["RENAME", "TO", new] if new != id && *new != base && copy != Some(*new) => {
                    leaf = Some(name(new)?);
                    format!("ALTER TABLE \"{id}\" RENAME TO \"{new}\"")
                }
                ["SET", "COMMENT", "=", text] if script_comment(text) => {
                    commented = true;
                    format!("COMMENT ON TABLE \"{id}\" IS {text}")
                }
                ["UNSET", "COMMENT"] => {
                    commented = false;
                    format!("COMMENT ON TABLE \"{id}\" IS NULL")
                }
                ["ALTER", "COLUMN", col, "COMMENT", text]
                    if [key, value].contains(col) && script_comment(text) =>
                {
                    column_comment = true;
                    format!("COMMENT ON COLUMN \"{id}\".\"{col}\" IS {text}")
                }
                _ => return None,
            },
            ["DROP", "DYNAMIC", "TABLE", id] => {
                if Some(*id) == copy {
                    copy = None;
                } else if Some(*id) == leaf {
                    leaf = None;
                } else {
                    return None;
                }
                format!("DROP TABLE \"{id}\"")
            }
            _ => return None,
        };
        output.push(next);
    }
    (query.is_some() && output.len() == count).then_some(output)
}
