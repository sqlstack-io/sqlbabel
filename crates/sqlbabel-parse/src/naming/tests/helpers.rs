use serde_json::Value;
use sqlbabel_syntax::{Dialect, ParseOptions};

use crate::naming::tests::test_types::StrictReader;

/// The words of one of a probe fixture's lists, such as `refused`.
pub(crate) fn words<'fixture>(fixture: &'fixture Value, list: &str) -> Vec<&'fixture str> {
    fixture[list]
        .as_array()
        .expect("a word list")
        .iter()
        .filter_map(Value::as_str)
        .collect()
}

/// Each built dialect's strict parser, the one its SQL is read back with.
const STRICT_READERS: &[(Dialect, StrictReader)] = &[
    #[cfg(feature = "bigquery")]
    (Dialect::BigQuery, |sql| {
        sqlbabel_syntax_bigquery::parse_strict(sql).is_ok()
    }),
    #[cfg(feature = "clickhouse")]
    (Dialect::ClickHouse, |sql| {
        sqlbabel_syntax_clickhouse::parse_strict(sql).is_ok()
    }),
    #[cfg(feature = "databricks")]
    (Dialect::Databricks, |sql| {
        sqlbabel_syntax_databricks::parse_strict(sql).is_ok()
    }),
    #[cfg(feature = "duckdb")]
    (Dialect::DuckDB, |sql| {
        sqlbabel_syntax_duckdb::parse_strict(sql).is_ok()
    }),
    #[cfg(feature = "postgres")]
    (Dialect::PostgreSQL, |sql| {
        sqlbabel_syntax_postgres::parse_strict(sql).is_ok()
    }),
    #[cfg(feature = "sqlite")]
    (Dialect::SQLite, |sql| {
        sqlbabel_syntax_sqlite::parse_strict(sql).is_ok()
    }),
    #[cfg(feature = "sqlserver")]
    (Dialect::SqlServer, |sql| {
        sqlbabel_syntax_sqlserver::parse_strict(sql).is_ok()
    }),
    (Dialect::Snowflake, |sql| {
        sqlbabel_syntax_snowflake::parse_strict(sql, Dialect::Snowflake, &ParseOptions::default())
            .is_ok()
    }),
];

/// Whether the strict parser `dialect`'s SQL is read back with takes `sql`; `None` when it is not built.
pub(crate) fn sqlbabel_reads(sql: &str, dialect: Dialect) -> Option<bool> {
    STRICT_READERS
        .iter()
        .find(|(reader_dialect, _)| *reader_dialect == dialect)
        .map(|(_, read)| read(sql))
}
