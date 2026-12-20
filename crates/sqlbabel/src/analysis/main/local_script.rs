//! Local integer table and view scripts.

use std::collections::BTreeMap;

use crate::analysis::_helpers::functions::case_functions::variable_script;
use crate::analysis::_helpers::snowflake::conversion::{
    alter_relation, local_relation, local_statements, local_write, routed_write,
    sequence_statement, week_reads,
};
use crate::analysis::models::LocalRelation;

/// Convert a complete integer script. Never infer an existing table or session variable's type.
pub(crate) fn local_script(sql: &str, count: usize) -> Option<Vec<String>> {
    if sql.to_ascii_uppercase().contains("WEEK_START")
        && let Some(reads) = week_reads(sql)
    {
        return Some(reads);
    }
    let Some(statements) = local_statements(sql, count) else {
        return variable_script(sql, count);
    };
    let mut objects: BTreeMap<&str, LocalRelation<'_>> = BTreeMap::new();
    let mut sequences: BTreeMap<&str, crate::analysis::models::LocalSequence<'_>> = BTreeMap::new();
    let mut converted = Vec::with_capacity(count);
    let mut commented = false;
    for sql in &statements {
        let words = sql.split_ascii_whitespace().collect::<Vec<_>>();
        match words.as_slice() {
            ["INSERT", "ALL" | "FIRST", ..] | ["MERGE", ..] => {
                let write = routed_write(sql, &objects, &converted)?;
                converted.push(write);
                continue;
            }
            ["CREATE" | "ALTER" | "DROP", "SEQUENCE", ..]
            | ["CREATE", "OR", "ALTER", "SEQUENCE", ..] => {
                let (updated, statement) = sequence_statement(sequences, sql, &words)?;
                sequences = updated;
                converted.push(statement);
                continue;
            }
            ["BEGIN", "TRANSACTION"] | ["COMMIT"] | ["ROLLBACK"] => {}
            ["COMMENT", ..] => {
                local_write(sql, &words, &objects)?;
                commented = true;
            }
            ["CREATE", "TABLE", _, "CLONE", _] if commented => return None,
            ["CREATE", "TABLE", _, "AS", .., "LIMIT", "0"] if commented => return None,
            ["ALTER" | "DROP", ..] | ["CREATE", "OR", "ALTER", "TABLE", ..] => {
                let (updated, statement) = alter_relation(objects, sql, &words)?;
                objects = updated;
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
            _ => local_write(sql, &words, &objects)?,
        }
        converted.push(sql.clone());
    }
    Some(converted)
}
