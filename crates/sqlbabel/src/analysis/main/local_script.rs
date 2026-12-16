//! Local integer table scripts.

use crate::analysis::_helpers::snowflake_conversion::local_sql;

/// Convert a complete integer table script. Never infer the type of an existing table.
pub(crate) fn local_script(sql: &str, count: usize) -> Option<Vec<String>> {
    let statements: Vec<String> = sql
        .trim_end()
        .trim_end_matches(';')
        .split(';')
        .map(local_sql)
        .collect::<Option<_>>()?;
    let (create, mutations) = statements.split_first()?;
    let (table, _) = create.strip_prefix("CREATE TABLE ")?.split_once('(')?;
    if statements.len() != count || mutations.is_empty() {
        return None;
    }
    for mutation in mutations {
        let words = mutation.split_ascii_whitespace().collect::<Vec<_>>();
        let target = match words.as_slice() {
            ["INSERT", "INTO", name, ..]
            | ["UPDATE", name, ..]
            | ["DELETE", "FROM", name, ..]
            | ["TRUNCATE", "TABLE", name]
            | ["ALTER", "TABLE", name, "ADD", "COLUMN", ..] => *name,
            _ => return None,
        };
        if target != table.trim_end() {
            return None;
        }
    }
    Some(statements)
}
