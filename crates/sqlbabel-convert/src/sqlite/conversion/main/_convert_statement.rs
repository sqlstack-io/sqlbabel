//! `convert_statement`: DuckDB SQL for one SQLite statement, or the first refusal.

use crate::analysis::main::conversion_depth::conversion_depth;
use sqlbabel_blocks::checking::main::check_printed::check_printed;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_syntax::Expression;

use crate::sqlite::conversion::_helpers::queries::query::statement;
use crate::sqlite::conversion::_helpers::support::parameters::bind_parameters;
use crate::sqlite::conversion::_helpers::support::tree::refused;
use crate::sqlite::conversion::constants::MAX_TREE_DEPTH;
use crate::sqlite::conversion::models::Converted;

/// Converts a statement that defines every relation it reads, `source` its SQLite text, each parameter marker bound to one of `bindings`' literals, written in place of its `$n` where `inline`; DuckDB must parse and bind the result.
pub(crate) fn convert_statement(
    tree: &Expression,
    source: &str,
    bound: (&[(String, String)], bool),
) -> Result<Converted, Refusal> {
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
    let (node, parameters) = bind_parameters(node, source, bound, &log)?;
    let (sql, columns) = statement(&node, source, &log)?;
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
        parameters,
    })
}
