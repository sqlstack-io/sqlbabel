//! Step proofs: receipts showing a writer's lowering of a named step gives DuckDB's results on every input, and that mutations of it do not.

pub(crate) mod _helpers;
pub mod constants;
pub mod main;
pub mod models;
pub mod types;

#[cfg(test)]
mod tests;
