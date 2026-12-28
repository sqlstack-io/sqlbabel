//! The DuckDB conversion pipeline: parse, convert with the rules, or refuse.

mod _helpers;
pub mod main;
#[cfg(any(feature = "databricks", feature = "clickhouse"))]
pub mod models;
