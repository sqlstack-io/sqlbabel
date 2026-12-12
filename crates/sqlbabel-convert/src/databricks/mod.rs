//! Databricks SQL to DuckDB: the rules, the converter and the pipeline that runs them.

pub mod analysis;
pub(crate) mod clocks;
pub mod conversion;
pub(crate) mod estimates;
pub(crate) mod maths;
pub(crate) mod settings;
pub mod statement_keys;
pub(crate) mod text_formats;
pub mod zones;
