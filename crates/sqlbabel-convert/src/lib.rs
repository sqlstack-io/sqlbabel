//! The conversion pipeline: parse, classify, convert or refuse. Every conversion targets DuckDB but DuckDB's own, which targets BigQuery.

#![forbid(unsafe_code)]

pub mod analysis;
#[cfg(feature = "bigquery")]
pub mod bigquery;
#[cfg(feature = "clickhouse")]
pub mod clickhouse;
#[cfg(feature = "databricks")]
pub mod databricks;
#[cfg(feature = "duckdb")]
pub mod duckdb;
#[cfg(feature = "patterns")]
pub mod patterns;
#[cfg(feature = "postgres")]
pub mod postgres;
#[cfg(feature = "snowflake")]
pub mod snowflake;
#[cfg(feature = "sqlite")]
pub mod sqlite;
