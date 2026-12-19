//! Internal named stages in closed scripts. Each stage owns its files, keyed by relative path.

use std::collections::BTreeSet;

use crate::analysis::_helpers::snowflake_conversion::{
    stage_head, stage_name, stage_statements, stage_table,
};

/// Resolve every stage mutation against a store created in this script, never an existing object.
pub(crate) fn stage_script(sql: &str, count: usize) -> Option<Vec<String>> {
    let mut stages: BTreeSet<String> = BTreeSet::new();
    let mut tables: BTreeSet<String> = BTreeSet::new();
    let mut converted: Vec<String> = Vec::new();
    let mut created = false;
    for statement in stage_statements(sql, count)? {
        let (head, literal) = stage_head(statement)?;
        let words = head.split_ascii_whitespace().collect::<Vec<_>>();
        let target = match (words.as_slice(), literal) {
            (["CREATE", "TABLE", ..], None) => {
                let (name, table) = stage_table(statement)?;
                if !tables.insert(name) {
                    return None;
                }
                table
            }
            (["CREATE", "STAGE", name], None)
            | (
                [
                    "CREATE",
                    "STAGE",
                    name,
                    "DIRECTORY",
                    "=",
                    "(ENABLE",
                    "=",
                    "TRUE)",
                ],
                None,
            )
            | (["CREATE", "OR", "ALTER", "STAGE", name, "COMMENT", "="], Some(_)) => {
                let name = stage_name(name)?;
                if !stages.insert(name.clone()) {
                    return None;
                }
                created = true;
                let size = if words.get(3) == Some(&"DIRECTORY") {
                    ", size_bytes BIGINT GENERATED ALWAYS AS (octet_length(content))"
                } else {
                    ""
                };
                let create = format!(
                    "CREATE TEMP TABLE {name} (path VARCHAR PRIMARY KEY, content BLOB NOT NULL{size})"
                );
                match literal {
                    Some(value) => format!(
                        "BEGIN TRANSACTION; {create}; COMMENT ON TABLE temp.main.{name} IS '{value}'; COMMIT"
                    ),
                    None => create,
                }
            }
            (["ALTER", "STAGE", name, "SET", "COMMENT", "="], Some(value)) => {
                let name = stage_name(name)?;
                stages.get(&name)?;
                format!("COMMENT ON TABLE temp.main.{name} IS '{value}'")
            }
            (["ALTER", "STAGE", name, "RENAME", "TO", new], None) => {
                let name = stage_name(name)?;
                let new = stage_name(new)?;
                if name == new || !stages.remove(&name) || !stages.insert(new.clone()) {
                    return None;
                }
                format!("ALTER TABLE temp.main.{name} RENAME TO {new}")
            }
            (["DROP", "STAGE", name], None) => {
                let name = stage_name(name)?;
                if !stages.remove(&name) {
                    return None;
                }
                format!("DROP TABLE temp.main.{name}")
            }
            _ => return None,
        };
        converted.push(target);
    }
    created.then_some(converted)
}
