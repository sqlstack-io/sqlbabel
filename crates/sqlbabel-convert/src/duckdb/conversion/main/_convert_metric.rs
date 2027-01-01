//! Bind a metric to a temporary input before selecting the writer.

use crate::analysis::main::conversion_depth::conversion_depth;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::tokens::models::Dialect;

use crate::duckdb::conversion::_helpers::queries::metric_input::metric_query;
#[cfg(feature = "clickhouse")]
use crate::duckdb::conversion::main::_convert_clickhouse::convert_clickhouse;
#[cfg(feature = "databricks")]
use crate::duckdb::conversion::main::_convert_databricks::convert_databricks;
use crate::duckdb::conversion::main::_convert_statement::convert_statement;
use crate::duckdb::conversion::models::{Converted, DuckdbOptions};

/// Convert a single aggregate over a closed temporary table, if the input has that shape.
pub(in crate::duckdb) fn convert_metric(
    setup: &sqlbabel_syntax::Expression,
    sql: &sqlbabel_syntax::Expression,
    (target, options): (Dialect, DuckdbOptions),
) -> Option<Result<Converted, Refusal>> {
    if let Err(refusal) = conversion_depth(setup).and_then(|_| conversion_depth(sql)) {
        return Some(Err(refusal));
    }
    let Ok(tree) = metric_query(setup, sql) else {
        return None;
    };
    Some(match target {
        Dialect::BigQuery => convert_statement(&tree, options, None),
        #[cfg(feature = "clickhouse")]
        Dialect::ClickHouse => convert_clickhouse(&tree, false),
        #[cfg(feature = "databricks")]
        Dialect::Databricks => convert_databricks(&tree, None, (None, false)),
        _ => Err(crate::duckdb::conversion::_helpers::support::tree::refused(
            "metric",
            "unsupported metric writer".to_owned(),
        )),
    })
}
