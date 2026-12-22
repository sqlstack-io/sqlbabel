//! `clickhouse_policy`: the compiled-in ClickHouse policy, parsed once.

use std::sync::OnceLock;

use crate::clickhouse::constants::POLICY_TEXT;
use crate::policy::main::parse_policy_text::parse_policy_text;
use crate::policy::models::Policy;

/// The compiled-in ClickHouse policy, which the command-line tests parse; empty only if it were invalid.
pub fn clickhouse_policy() -> &'static Policy {
    static PARSED: OnceLock<Policy> = OnceLock::new();
    PARSED.get_or_init(|| parse_policy_text(POLICY_TEXT).unwrap_or_default())
}
