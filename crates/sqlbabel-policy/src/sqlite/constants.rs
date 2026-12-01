//! The SQLite policy text.

/// The SQLite policy, compiled in for the known differences its conversions rely on.
pub const POLICY_TEXT: &str = include_str!("../../policy-sqlite.toml");
