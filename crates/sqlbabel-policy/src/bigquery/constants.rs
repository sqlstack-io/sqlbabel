//! The BigQuery policy text.

/// The BigQuery policy, compiled in for the known differences its conversions rely on.
pub const POLICY_TEXT: &str = include_str!("../../policy-bigquery.toml");
