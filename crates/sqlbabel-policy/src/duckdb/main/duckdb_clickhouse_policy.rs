//! The DuckDB → ClickHouse comparison policy.

use std::sync::OnceLock;

use crate::policy::main::parse_policy_text::parse_policy_text;
use crate::policy::models::Policy;

/// The built-in policy for converting DuckDB queries to ClickHouse.
pub fn duckdb_clickhouse_policy() -> &'static Policy {
    static PARSED: OnceLock<Policy> = OnceLock::new();
    PARSED.get_or_init(|| {
        parse_policy_text(crate::duckdb::constants::CLICKHOUSE_POLICY_TEXT).unwrap_or_default()
    })
}
