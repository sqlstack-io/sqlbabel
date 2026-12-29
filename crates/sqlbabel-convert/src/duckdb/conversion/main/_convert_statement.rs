//! `convert_statement`: BigQuery SQL for one DuckDB statement, or the first refusal.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_parse::bigquery::parse_strict;
use sqlbabel_syntax::{Expression, ExpressionWalk};
use std::collections::BTreeMap;

use crate::duckdb::conversion::_helpers::queries::declared::{declared_query, plain};
use crate::duckdb::conversion::_helpers::queries::query::statement;
use crate::duckdb::conversion::_helpers::support::javascript::javascript_setup;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::_helpers::support::tree::{Payload, outside, refused};
use crate::duckdb::conversion::constants::{BIGQUERY_COLUMN_LIMIT, MAX_TREE_DEPTH};
use crate::duckdb::conversion::models::{Converted, DuckdbOptions};
use sqlbabel_syntax::tokens::models::Dialect;

/// Converts a statement that defines every relation it reads; BigQuery's parser must read the result whole as one statement.
pub(crate) fn convert_statement(
    tree: &Expression,
    options: DuckdbOptions,
    project: Option<(&Payload, &BTreeMap<String, String>)>,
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
    let ((sql, tail), columns, warning) = match project
        .and_then(|(tables, _)| declared_query(&node, tables, (&log, Dialect::BigQuery)))
    {
        Some(result) => result?,
        None => {
            let (sql, columns) = statement(&node, &log, options)?;
            if project.is_some_and(|(_, outputs)| !outputs.is_empty()) {
                return Err(outside(
                    "column",
                    "output mappings require declared tables".to_owned(),
                ));
            }
            ((sql, String::new()), columns, None)
        }
    };
    let (sql, columns) = match project {
        Some((_, outputs)) => physical_outputs(sql, columns, outputs)?,
        None => (sql, columns),
    };
    let sql = sql + &tail;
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

/// Only the result schema needs physical labels. Preserve references inside the query.
fn physical_outputs(
    sql: String,
    mut columns: Columns,
    outputs: &BTreeMap<String, String>,
) -> Result<(String, Columns), Refusal> {
    let mut projection: Vec<String> = Vec::new();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut mapped = 0;
    for (label, _) in &mut columns {
        let source = quoted(label);
        if label.contains('.') {
            let name = outputs.get(label).ok_or_else(|| {
                outside(
                    "column",
                    format!("BigQuery needs an explicit output mapping for `{label}`"),
                )
            })?;
            if !plain(name) || name.len() > BIGQUERY_COLUMN_LIMIT {
                return Err(outside(
                    "column",
                    format!("invalid BigQuery output name `{name}` for `{label}`"),
                ));
            }
            label.clone_from(name);
            mapped += 1;
        }
        if !outputs.is_empty() {
            if !seen.insert(label.to_ascii_lowercase()) {
                return Err(outside(
                    "column",
                    format!("repeated BigQuery output `{label}`"),
                ));
            }
            projection.push(format!("q.{source} AS {}", quoted(label)));
        }
    }
    if mapped != outputs.len() {
        return Err(outside(
            "column",
            "map only dotted result labels with exact case".to_owned(),
        ));
    }
    if mapped == 0 {
        return Ok((sql, columns));
    }
    Ok((
        format!("SELECT {} FROM ({sql}) AS q", projection.join(", ")),
        columns,
    ))
}
