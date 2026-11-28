//! DuckDB's own check of the SQL SQLBabel prints: it must parse as one statement and bind.

pub(crate) mod _helpers;
pub mod constants;
pub mod errors;
pub mod main;
pub mod models;
pub mod types;

#[cfg(test)]
mod tests;
