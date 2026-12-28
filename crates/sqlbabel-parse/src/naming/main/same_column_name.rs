//! `same_column_name`: comparison after resolving column spelling.

use sqlbabel_syntax::Dialect;

/// Compare resolved columns; `None` for missing SQL Server collation or unverified Unicode case rules.
pub fn same_column_name(left: &str, right: &str, dialect: Dialect) -> Option<bool> {
    if left == right {
        return Some(true);
    }
    match dialect {
        Dialect::SqlServer => None,
        Dialect::Snowflake | Dialect::PostgreSQL | Dialect::ClickHouse => Some(false),
        Dialect::BigQuery | Dialect::Databricks if !left.is_ascii() || !right.is_ascii() => None,
        Dialect::DuckDB | Dialect::SQLite | Dialect::BigQuery | Dialect::Databricks => {
            Some(left.eq_ignore_ascii_case(right))
        }
    }
}
