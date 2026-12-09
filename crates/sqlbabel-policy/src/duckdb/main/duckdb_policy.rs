//! `duckdb_policy`: the compiled-in DuckDB → BigQuery policy, parsed once.

use std::sync::OnceLock;

use crate::duckdb::constants::POLICY_TEXT;
use crate::policy::main::parse_policy_text::parse_policy_text;
use crate::policy::models::Policy;

/// The compiled-in DuckDB → BigQuery policy; empty only if it were invalid.
pub fn duckdb_policy() -> &'static Policy {
    static PARSED: OnceLock<Policy> = OnceLock::new();
    PARSED.get_or_init(|| parse_policy_text(POLICY_TEXT).unwrap_or_default())
}
