//! `bound_execution`: whether a line executes a bound SQLite case's prepared statement.

use crate::analysis::constants::BOUND_EXECUTE;

/// Whether `sql` executes a bound case's prepared statement with its typed literals: one line the formatter does not read, laid out as itself.
pub fn bound_execution(sql: &str) -> bool {
    sql.starts_with(BOUND_EXECUTE) && sql.ends_with(')') && !sql.contains('\n')
}
