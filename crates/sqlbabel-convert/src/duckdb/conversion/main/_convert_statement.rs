//! `convert_statement`: BigQuery SQL for one DuckDB statement, or the first refusal.

use crate::analysis::main::conversion_depth::conversion_depth;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_parse::bigquery::parse_strict;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::queries::declared::declared_query;
use crate::duckdb::conversion::_helpers::queries::query::statement;
use crate::duckdb::conversion::_helpers::support::javascript::javascript_setup;
use crate::duckdb::conversion::_helpers::support::tree::refused;
use crate::duckdb::conversion::constants::MAX_TREE_DEPTH;
use crate::duckdb::conversion::models::{Converted, DuckdbOptions};
use sqlbabel_syntax::tokens::models::Dialect;

/// Converts a statement that defines every relation it reads; BigQuery's parser must read the result whole as one statement.
pub(crate) fn convert_statement(
    tree: &Expression,
    options: DuckdbOptions,
    tables: Option<&serde_json::Map<String, serde_json::Value>>,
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
    let (sql, columns, warning) =
        match tables.and_then(|tables| declared_query(&node, tables, (&log, Dialect::BigQuery))) {
            Some(result) => result?,
            None => {
                let (sql, columns) = statement(&node, &log, options)?;
                (sql, columns, None)
            }
        };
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
    let setup = javascript_setup(&parsed.statements[0], options.view, &log)?;
    Ok(Converted {
        sql,
        setup,
        columns,
        warning,
        provenance: log.finish(),
    })
}
