//! Convert a temporary metric input and the metric query over it for the UTC ClickHouse writer profile.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::analysis::_helpers::metric_input::metric_query;
use crate::duckdb::conversion::main::_convert_clickhouse::convert_clickhouse;
use crate::duckdb::conversion::models::Converted;

/// The ClickHouse program of a metric query over the literal rows a temporary table holds; `None` when the setup or query is not that shape.
pub fn analyze_clickhouse_metric(setup: &str, sql: &str) -> Option<Result<Converted, Refusal>> {
    let closed = metric_query(setup, sql)?;
    Some(convert_clickhouse(&closed, false))
}
