//! `adapter_dialect`: adapter names supported by the native readers.

use sqlbabel_syntax::Dialect;

/// Resolve an adapter independently of the enabled parser features. Unknown adapters, including Redshift, have no substitute.
pub fn adapter_dialect(name: &str) -> Option<Dialect> {
    match name.trim().to_ascii_lowercase().as_str() {
        "snowflake" | "sf.sql" => Some(Dialect::Snowflake),
        "duckdb" | "duckdb.sql" | "motherduck" => Some(Dialect::DuckDB),
        "postgres" | "pg.sql" | "postgresql" => Some(Dialect::PostgreSQL),
        "sqlite" => Some(Dialect::SQLite),
        "bigquery" | "bq.sql" => Some(Dialect::BigQuery),
        "clickhouse" | "clickhouse.sql" => Some(Dialect::ClickHouse),
        "databricks" | "databricks.sql" => Some(Dialect::Databricks),
        "sqlserver" | "ms.sql" | "tsql" | "mssql" => Some(Dialect::SqlServer),
        _ => None,
    }
}
