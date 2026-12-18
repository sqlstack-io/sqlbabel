//! Local integer table and view scripts.

use std::collections::BTreeMap;

use crate::analysis::_helpers::snowflake_conversion::{local_relation, local_sql};
use crate::analysis::constants::VIEW;
use crate::analysis::models::LocalRelation;

/// Convert a complete integer table script. Never infer the type of an existing table.
pub(crate) fn local_script(sql: &str, count: usize) -> Option<Vec<String>> {
    let statements: Vec<String> = sql
        .trim_end()
        .trim_end_matches(';')
        .split(';')
        .map(local_sql)
        .collect::<Option<_>>()?;
    if statements.len() != count || count <= 1 {
        return None;
    }
    let mut objects: BTreeMap<&str, LocalRelation<'_>> = BTreeMap::new();
    for sql in &statements {
        let words = sql.split_ascii_whitespace().collect::<Vec<_>>();
        let referenced = |name: &str| objects.values().any(|item| item.view_source == Some(name));
        let table = |name: &str| objects.get(name).filter(|item| item.view_source.is_none());
        match words.as_slice() {
            ["CREATE", _, name, ..] => {
                let object = local_relation(sql, &words, &objects)?;
                if objects.insert(name, object).is_some() {
                    return None;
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
            ["INSERT", "INTO", name, ..]
                if sql.split(',').count() == table(name)?.columns.len() => {}
            ["UPDATE", name, "SET", column, "=", _, "WHERE", key, ..]
                if table(name)?.columns.contains(column) && table(name)?.columns.contains(key) => {}
            ["DELETE", "FROM", name, "WHERE", key, ..] if table(name)?.columns.contains(key) => {}
            ["TRUNCATE", "TABLE", name] if table(name).is_some() => {}
            ["ALTER", "TABLE", name, "ADD", "COLUMN", column, _]
                if !referenced(name)
                    && table(name).is_some()
                    && objects.get_mut(name)?.columns.insert(column) => {}
            _ => return None,
        }
    }
    Some(statements)
}
