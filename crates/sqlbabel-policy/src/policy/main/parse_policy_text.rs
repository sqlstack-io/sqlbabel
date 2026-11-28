//! `parse_policy_text`: validate a policy's text, such as one compiled in.

use crate::policy::_helpers::parsing::parse_policy;
use crate::policy::errors::PolicyError;
use crate::policy::models::Policy;

/// Validates policy `text` against the schema and every policy rule.
pub fn parse_policy_text(text: &str) -> Result<Policy, PolicyError> {
    parse_policy(text)
}
