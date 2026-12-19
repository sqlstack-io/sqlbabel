//! The conversion pipeline: parse, convert with the rules, or refuse.

pub(crate) mod _helpers;
pub mod constants;
pub(crate) mod errors;
pub mod main;
pub mod models;
pub(crate) mod types;

#[cfg(test)]
mod tests;
