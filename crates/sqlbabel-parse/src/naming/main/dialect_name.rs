//! `dialect_name`: the display name used in reader messages.

use sqlbabel_syntax::Dialect;

/// The warehouse name for display, independent of adapter spelling.
pub fn dialect_name(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Snowflake => "Snowflake",
        Dialect::DuckDB => "DuckDB",
        Dialect::PostgreSQL => "PostgreSQL",
        Dialect::SQLite => "SQLite",
        Dialect::BigQuery => "BigQuery",
        Dialect::ClickHouse => "ClickHouse",
        Dialect::Databricks => "Databricks",
        Dialect::SqlServer => "SQL Server",
    }
}
