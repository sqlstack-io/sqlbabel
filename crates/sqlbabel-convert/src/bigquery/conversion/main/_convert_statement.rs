//! `convert_statement`: DuckDB SQL for one BigQuery statement, or the first refusal.

use sqlbabel_blocks::checking::main::check_printed::check_printed;
use sqlbabel_diagnostics::provenance::constants::QUERY_CONSTRUCT;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::bigquery::conversion::_helpers::queries::query::statement;
use crate::bigquery::conversion::_helpers::support::tree::refused;
use crate::bigquery::conversion::_helpers::support::zones::reads_region_rules;
use crate::bigquery::conversion::constants::{MAX_TREE_DEPTH, ZONE_RULES_DIVERGENCE};
use crate::bigquery::conversion::models::Converted;

/// Converts a statement that defines every relation it reads; DuckDB must parse and bind the result. A statement reading a region's rules relies on ZONE_RULES_DIVERGENCE.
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
    if reads_region_rules(&sql) {
        log.divergence(ZONE_RULES_DIVERGENCE, QUERY_CONSTRUCT);
    }
    Ok(Converted {
        sql,
        columns,
        provenance: log.finish(),
    })
}
