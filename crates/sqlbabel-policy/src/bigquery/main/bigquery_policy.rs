//! `bigquery_policy`: the compiled-in BigQuery policy, parsed once.

use std::sync::OnceLock;

use crate::bigquery::constants::POLICY_TEXT;
use crate::policy::main::parse_policy_text::parse_policy_text;
use crate::policy::models::Policy;

/// The compiled-in BigQuery policy; empty only if it were invalid.
pub fn bigquery_policy() -> &'static Policy {
    static PARSED: OnceLock<Policy> = OnceLock::new();
    PARSED.get_or_init(|| parse_policy_text(POLICY_TEXT).unwrap_or_default())
}
