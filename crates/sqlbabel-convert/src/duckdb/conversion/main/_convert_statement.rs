//! `convert_statement`: BigQuery SQL for one DuckDB statement, or the first refusal.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_parse::bigquery::parse_strict;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::duckdb::conversion::_helpers::queries::query::statement;
use crate::duckdb::conversion::_helpers::support::javascript::{
    called_helpers, gamma_columns, ported,
};
use crate::duckdb::conversion::_helpers::support::tree::{refused, refused_function};
use crate::duckdb::conversion::constants::{JAVASCRIPT_VIEW_REFUSAL, MAX_TREE_DEPTH};
use crate::duckdb::conversion::models::{Converted, DuckdbOptions};

/// Converts a statement that defines every relation it reads; BigQuery's parser must read the result whole as one statement.
pub(crate) fn convert_statement(
    tree: &Expression,
    options: DuckdbOptions,
) -> Result<Converted, Refusal> {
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
    let (sql, columns) = statement(&node, &log, options)?;
    let parsed = parse_strict(&sql).map_err(|failure| {
        refused(
            "statement",
            format!("the emitted BigQuery SQL fails BigQuery's parse: {failure:?}"),
        )
    })?;
    if !parsed.gaps.is_empty() || parsed.statements.len() != 1 {
        return Err(refused(
            "statement",
            "the emitted BigQuery SQL is not one statement BigQuery's parser reads whole"
                .to_owned(),
        ));
    }
    let called = called_helpers(&parsed.statements[0]);
    if options.view
        && let Some((helper, _)) = called.first()
    {
        return Err(refused_function(
            ported(helper),
            JAVASCRIPT_VIEW_REFUSAL.to_owned(),
        ));
    }
    if called.iter().any(|(name, _)| *name == "sqlbabel_gamma") {
        gamma_columns(&parsed.statements[0], &log)?;
    }
    Ok(Converted {
        sql,
        setup: called
            .iter()
            .map(|(_, definition)| (*definition).to_owned())
            .collect(),
        columns,
        provenance: log.finish(),
    })
}
