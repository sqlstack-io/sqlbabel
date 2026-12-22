//! The evidence policy, which holds every setting a failing case could weaken, and the user configuration.

#![forbid(unsafe_code)]

#[cfg(feature = "bigquery")]
pub mod bigquery;
#[cfg(feature = "clickhouse")]
pub mod clickhouse;
pub mod config;
#[cfg(feature = "databricks")]
pub mod databricks;
#[cfg(feature = "duckdb")]
pub mod duckdb;
pub mod known_differences;
pub mod policy;
#[cfg(feature = "postgres")]
pub mod postgres;
#[cfg(feature = "sqlite")]
pub mod sqlite;
