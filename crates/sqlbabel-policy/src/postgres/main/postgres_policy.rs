//! `postgres_policy`: the compiled-in PostgreSQL policy, parsed once.

use std::sync::OnceLock;

use crate::policy::main::parse_policy_text::parse_policy_text;
use crate::policy::models::Policy;
use crate::postgres::constants::POLICY_TEXT;

/// The compiled-in PostgreSQL policy, which the command-line tests parse; empty only if it were invalid.
pub fn postgres_policy() -> &'static Policy {
    static PARSED: OnceLock<Policy> = OnceLock::new();
    PARSED.get_or_init(|| parse_policy_text(POLICY_TEXT).unwrap_or_default())
}
