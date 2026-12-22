//! Spark's lexer (SqlBaseLexer.g4) with Databricks' `?::` operator.

pub(crate) mod _helpers;
pub mod constants;
pub mod main;
pub mod models;

#[cfg(test)]
mod tests;
