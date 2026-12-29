//! `same_relation_name`: comparison after resolving table spelling.

use crate::naming::main::same_column_name::same_column_name;
use sqlbabel_syntax::Dialect;

/// Compare resolved table name parts under default settings (case-sensitive BigQuery datasets); `None` if uncertain.
pub fn same_relation_name(left: &str, right: &str, dialect: Dialect) -> Option<bool> {
    match dialect {
        Dialect::BigQuery => Some(left == right),
        _ => same_column_name(left, right, dialect),
    }
}
