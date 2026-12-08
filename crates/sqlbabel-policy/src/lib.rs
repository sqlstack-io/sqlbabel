//! The evidence policy, which holds every setting a failing case could weaken, and the user configuration.

#![forbid(unsafe_code)]

#[cfg(feature = "bigquery")]
pub mod bigquery;
pub mod config;
#[cfg(feature = "databricks")]
pub mod databricks;
pub mod known_differences;
pub mod policy;
#[cfg(feature = "postgres")]
pub mod postgres;
#[cfg(feature = "sqlite")]
pub mod sqlite;
