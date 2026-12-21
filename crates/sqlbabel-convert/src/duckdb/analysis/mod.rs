//! The DuckDB conversion pipeline: parse, convert with the rules, or refuse.

#[cfg(feature = "databricks")]
mod _helpers;
pub mod main;
