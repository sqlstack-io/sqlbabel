//! `convert_statement`: DuckDB SQL for one PostgreSQL statement, or the first refusal.

use sqlbabel_blocks::checking::main::check_printed::check_printed;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::postgres::conversion::_helpers::queries::query::statement;
use crate::postgres::conversion::_helpers::support::tree::refused;
use crate::postgres::conversion::constants::MAX_TREE_DEPTH;
use crate::postgres::conversion::models::Converted;

/// Converts a statement that defines every relation it reads; DuckDB must parse and bind the result.
pub(crate) fn convert_statement(tree: &Expression) -> Result<Converted, Refusal> {
    let depth = tree.tree_depth();
    if depth > MAX_TREE_DEPTH {
        return Err(Refusal {
            construct: None,
            location: None,
            category: RefusalCategory::ConversionBudget,
            reason: format!(
                "the statement nests {depth} levels deep, beyond the {MAX_TREE_DEPTH} conversion accepts"
            ),
        });
    }
    let node = serde_json::to_value(tree)
        .map_err(|error| refused("statement", format!("the tree does not serialise: {error}")))?;
    let log = ProvenanceLog::default();
    let (sql, columns) = statement(&node, &log)?;
    check_printed(&sql, (&|_| None, &|_| None)).map_err(|failure| {
        refused(
            "statement",
            format!("the emitted DuckDB SQL fails DuckDB's check: {failure}"),
        )
    })?;
    Ok(Converted {
        sql,
        columns,
        provenance: log.finish(),
    })
}

/// The calls converting `tree` types, by name and argument type families, whether or not the statement then converts.
pub(crate) fn statement_calls(tree: &Expression) -> Vec<(String, Vec<String>)> {
    if tree.tree_depth() > MAX_TREE_DEPTH {
        return Vec::new();
    }
    let Ok(node) = serde_json::to_value(tree) else {
        return Vec::new();
    };
    let log = ProvenanceLog::default();
    let _converted = statement(&node, &log);
    log.typed_calls()
}
