//! `statement_tree`: a statement's tree as conversion reads its names.

use serde_json::Value;
use sqlbabel_syntax::Expression;

use crate::snowflake::conversion::_helpers::support::tree::session_tree;
use crate::snowflake::conversion::models::ConversionOptions;

/// `statement` as a tree with quoted identifiers folded when the session ignores their case, so a count over it resolves names as conversion did; a statement conversion could not fold never reaches a count, and stays as written.
pub(in crate::snowflake) fn statement_tree(
    statement: &Expression,
    options: &ConversionOptions,
) -> Value {
    let raw = serde_json::to_value(statement).unwrap_or_default();
    session_tree(&raw, options.quoted_identifiers_ignore_case).unwrap_or(raw)
}
