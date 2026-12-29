//! Convert a DuckDB query and check that ClickHouse reads it whole.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::clickhouse::parse::main::parse::parse;
use sqlbabel_syntax::{Dialect, Expression, ExpressionWalk};

use crate::duckdb::conversion::_helpers::queries::clickhouse::query;
use crate::duckdb::conversion::_helpers::queries::declared::declared_query;
use crate::duckdb::conversion::_helpers::support::tree::{Payload, refused};
use crate::duckdb::conversion::constants::MAX_TREE_DEPTH;
use crate::duckdb::conversion::models::Converted;

/// Lower step calls only when `steps` says a reader's site table placed them.
pub(in crate::duckdb) fn convert_clickhouse(
    tree: &Expression,
    tables: Option<&Payload>,
    steps: bool,
) -> Result<Converted, Refusal> {
    if tree.tree_depth() > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            "query exceeds the conversion depth limit".to_owned(),
        ));
    }
    let node = serde_json::to_value(tree).map_err(|e| refused("statement", e.to_string()))?;
    let log = ProvenanceLog::default();
    if steps {
        log.allow_step_calls();
    }
    let (sql, columns) = match tables
        .filter(|tables| !tables.is_empty())
        .and_then(|tables| declared_query(&node, tables, (&log, Dialect::ClickHouse)))
    {
        Some(result) => {
            let (mut sql, columns, _) = result?;
            sql.push_str(" SETTINGS join_use_nulls = 1, enable_positional_arguments = 1, prefer_column_name_to_alias = 1, enable_extended_results_for_datetime_functions = 1");
            (sql, columns)
        }
        None => query(&node, &log)?,
    };
    if !parse(&sql).is_ok_and(|p| p.gaps.is_empty() && p.statements.len() == 1) {
        return Err(refused(
            "statement",
            "ClickHouse must read one complete query".to_owned(),
        ));
    }
    Ok(Converted {
        sql,
        columns,
        setup: Vec::new(),
        warning: None,
        provenance: log.finish(),
    })
}
