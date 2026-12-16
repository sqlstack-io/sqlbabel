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
    let (table, definitions) = create.strip_prefix("CREATE TABLE ")?.split_once(" (")?;
    let mut columns: std::collections::BTreeSet<&str> = Default::default();
    for definition in definitions.split(", ") {
        if !columns.insert(definition.split_once(' ')?.0) {
            return None;
        }
    }
    if statements.len() != count || mutations.is_empty() {
        return None;
    }
    for mutation in mutations {
        let words = mutation.split_ascii_whitespace().collect::<Vec<_>>();
        let target = match words.as_slice() {
            ["INSERT", "INTO", name, ..] if mutation.split(',').count() == columns.len() => *name,
            ["UPDATE", name, "SET", column, "=", _, "WHERE", key, ..]
                if columns.contains(column) && columns.contains(key) =>
            {
                *name
            }
            ["DELETE", "FROM", name, "WHERE", key, ..] if columns.contains(key) => *name,
            ["TRUNCATE", "TABLE", name] => *name,
            ["ALTER", "TABLE", name, "ADD", "COLUMN", column, _] if columns.insert(*column) => {
                *name
            }
            _ => return None,
        };
        if target != table {
            return None;
        }
    }
    Some(statements)
}
