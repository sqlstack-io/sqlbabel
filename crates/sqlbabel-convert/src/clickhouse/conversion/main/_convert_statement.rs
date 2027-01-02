//! `convert_statement`: DuckDB SQL for one ClickHouse statement, or the first refusal.

use crate::analysis::main::conversion_depth::conversion_depth;

use sqlbabel_blocks::checking::main::check_printed::check_printed;
use sqlbabel_blocks::steps::main::site_step::site_step;
use sqlbabel_blocks::steps::main::sites::sites;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_syntax::Expression;

use crate::clickhouse::conversion::_helpers::queries::query::statement;
use crate::clickhouse::conversion::_helpers::support::tree::refused;
use crate::clickhouse::conversion::constants::MAX_TREE_DEPTH;
use crate::clickhouse::conversion::models::Converted;

/// Converts a statement that defines every relation it reads; DuckDB must parse and bind the result.
pub(crate) fn convert_statement(tree: &Expression) -> Result<Converted, Refusal> {
    let depth = conversion_depth(tree)?;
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
    let (sql, step_sites) = sites(&sql, &log).map_err(|reason| refused("statement", reason))?;
    let mut steps: Vec<String> = step_sites.iter().map(site_step).collect();
    steps.sort();
    steps.dedup();
    check_printed(&sql, (&|_| None, &|_| None)).map_err(|failure| {
        refused(
            "statement",
            format!("the emitted DuckDB SQL fails DuckDB's check: {failure}"),
        )
    })?;
    Ok(Converted {
        sql,
        columns,
        step_sites,
        steps,
        provenance: log.finish(),
    })
}
