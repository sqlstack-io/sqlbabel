//! The conversion pipeline: parse, classify, convert or refuse. Every conversion targets DuckDB.

#![forbid(unsafe_code)]

pub mod analysis;
#[cfg(feature = "clickhouse")]
pub mod clickhouse;
#[cfg(feature = "databricks")]
pub mod databricks;
#[cfg(feature = "postgres")]
pub mod postgres;
#[cfg(feature = "snowflake")]
pub mod snowflake;
#[cfg(feature = "sqlite")]
pub mod sqlite;
