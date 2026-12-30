//! `statement_calls`: the calls converting one PostgreSQL statement types, whether or not it converts.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::postgres::conversion::_helpers::queries::query::statement;
use crate::postgres::conversion::constants::MAX_TREE_DEPTH;

/// The calls converting `tree` types, by name and argument type families, whether or not the statement then converts.
pub(crate) fn statement_calls(tree: &Expression) -> Vec<(String, Vec<String>)> {
    let (depth, clause) = tree.depth_and_clause();
    if clause.is_some() || depth > MAX_TREE_DEPTH {
        return Vec::new();
    }
    let Ok(node) = serde_json::to_value(tree) else {
        return Vec::new();
    };
    let log = ProvenanceLog::default();
    let _converted = statement(&node, &log);
    log.typed_calls()
}
