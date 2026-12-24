//! Evidence: cases, content hashes, pending files, recorded results, DuckDB replay and audits.

#![forbid(unsafe_code)]

pub mod audit;
#[cfg(feature = "bigquery")]
pub mod bigquery;
pub mod cases;
#[cfg(feature = "clickhouse")]
pub mod clickhouse;
pub mod clock;
pub mod constants;
pub mod coverage;
#[cfg(feature = "databricks")]
pub mod databricks;
pub mod dialects;
#[cfg(feature = "duckdb")]
pub mod duckdb;
pub mod errors;
pub mod pending;
#[cfg(feature = "postgres")]
pub mod postgres;
pub mod replay;
pub mod results;
pub mod reverse;
#[cfg(feature = "snowflake")]
pub mod snowflake;
#[cfg(feature = "sqlite")]
pub mod sqlite;
pub mod steps;
pub mod verify;
