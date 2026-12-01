//! `sqlite_policy`: the compiled-in SQLite policy, parsed once.

use std::sync::OnceLock;

use crate::policy::main::parse_policy_text::parse_policy_text;
use crate::policy::models::Policy;
use crate::sqlite::constants::POLICY_TEXT;

/// The compiled-in SQLite policy, which the command-line tests parse; empty only if it were invalid.
pub fn sqlite_policy() -> &'static Policy {
    static PARSED: OnceLock<Policy> = OnceLock::new();
    PARSED.get_or_init(|| parse_policy_text(POLICY_TEXT).unwrap_or_default())
}
