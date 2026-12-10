//! `statement_calls`: the calls converting one DuckDB statement types, whether or not it converts.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::duckdb::conversion::_helpers::queries::query::statement;
use crate::duckdb::conversion::constants::MAX_TREE_DEPTH;
use crate::duckdb::conversion::models::DuckdbOptions;

/// The calls converting `tree` types, by name and argument type families, whether or not the statement then converts.
pub(crate) fn statement_calls(tree: &Expression) -> Vec<(String, Vec<String>)> {
    if tree.tree_depth() > MAX_TREE_DEPTH {
        return Vec::new();
    }
    let Ok(node) = serde_json::to_value(tree) else {
        return Vec::new();
    };
    let log = ProvenanceLog::default();
    let _converted = statement(&node, &log, DuckdbOptions::default());
    log.typed_calls()
}
