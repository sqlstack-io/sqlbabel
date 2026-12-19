//! Local integer table and view scripts.

use std::collections::BTreeMap;

use crate::analysis::_helpers::case_functions::variable_script;
use crate::analysis::_helpers::snowflake_conversion::{
    local_relation, local_statements, local_write, sequence_statement, swap_tables,
};
use crate::analysis::_helpers::snowflake_writes::routed_write;
use crate::analysis::constants::VIEW;
use crate::analysis::models::LocalRelation;

/// Convert a complete integer script. Never infer an existing table or session variable's type.
pub(crate) fn local_script(sql: &str, count: usize) -> Option<Vec<String>> {
    let Some(statements) = local_statements(sql, count) else {
        return variable_script(sql, count);
    };
    let mut objects: BTreeMap<&str, LocalRelation<'_>> = BTreeMap::new();
    let mut sequences = BTreeMap::new();
    let mut converted = Vec::with_capacity(count);
    let mut commented = false;
    for sql in &statements {
        let words = sql.split_ascii_whitespace().collect::<Vec<_>>();
        let referenced = |name: &str| objects.values().any(|item| item.view_source == Some(name));
        match words.as_slice() {
            ["CREATE", "OR", "ALTER", "TABLE", name, ..] => {
                let shape = local_relation(sql, &words, &objects)?;
                if referenced(name) {
                    return None;
                }
                let object = objects.get_mut(name)?;
                let (new, previous) = shape.columns.split_last()?;
                if previous != object.columns
                    || object.columns.contains(new)
                    || object.not_null
                    || object.default_column.is_some()
                    || object.view_source.is_some()
                {
                    return None;
                }
                object.columns.push(new);
                converted.push(format!("ALTER TABLE {name} ADD COLUMN {new} DECIMAL(38,0)"));
                continue;
            }
            [
                "ALTER",
                "TABLE",
                name,
                "ALTER",
                "COLUMN",
                column,
                "DROP",
                "DEFAULT",
            ] if !referenced(name) && objects.get(name)?.default_column == Some(*column) => {
                objects.get_mut(name)?.default_column = None;
            }
            ["INSERT", "ALL" | "FIRST", ..] | ["MERGE", ..] => {
                let write = routed_write(sql, &objects, &converted)?;
                converted.push(write);
                continue;
            }
            ["CREATE" | "ALTER" | "DROP", "SEQUENCE", ..]
            | ["CREATE", "OR", "ALTER", "SEQUENCE", ..] => {
                converted.push(sequence_statement(&mut sequences, sql, &words)?);
                continue;
            }
            ["BEGIN", "TRANSACTION"] | ["COMMIT"] | ["ROLLBACK"] => {}
            ["COMMENT", ..] => {
                local_write(sql, &words, &objects)?;
                commented = true;
            }
            ["CREATE", "TABLE", _, "CLONE", _] if commented => return None,
            ["CREATE", "TABLE", _, "AS", .., "LIMIT", "0"] if commented => return None,
            ["ALTER", "TABLE", name, "SWAP", "WITH", other] => {
                if referenced(name) || referenced(other) {
                    return None;
                }
                let (swapped, statement) = swap_tables(objects, name, other)?;
                objects = swapped;
                converted.push(statement);
                continue;
            }
            ["CREATE", _, name, ..] => {
                let object = local_relation(sql, &words, &objects)?;
                if objects.insert(name, object).is_some() {
                    return None;
                }
                if let ["CREATE", "TABLE", _, "CLONE", source] = words.as_slice() {
                    converted.push(format!(
                        "BEGIN TRANSACTION; CREATE TABLE {name} AS SELECT * FROM {source}; COMMIT"
                    ));
                    continue;
                }
            }
            ["ALTER", kind, name, "RENAME", "TO", _] | ["DROP", kind, name] => {
                if referenced(name) {
                    return None;
                }
                let object = objects.remove(name)?;
                if (*kind == VIEW) != object.view_source.is_some() {
                    return None;
                }
                if let ["ALTER", _, _, "RENAME", "TO", new] = words.as_slice()
                    && objects.insert(new, object).is_some()
                {
                    return None;
                }
            }
            ["ALTER", "TABLE", name, "ADD", "COLUMN", column, _]
                if !referenced(name)
                    && objects.get(name)?.view_source.is_none()
                    && !objects.get(name)?.columns.contains(column) =>
            {
                objects.get_mut(name)?.columns.push(column);
            }
            _ => local_write(sql, &words, &objects)?,
        }
        converted.push(sql.clone());
    }
    Some(converted)
}
