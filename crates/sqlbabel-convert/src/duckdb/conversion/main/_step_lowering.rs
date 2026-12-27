//! A writer's current lowering of a named step and the settings it runs under.

use std::collections::BTreeMap;

use sqlbabel_blocks::steps::models::SortOrder;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

#[cfg(feature = "databricks")]
use crate::duckdb::conversion::_helpers::databricks::step_calls::databricks_step;
use crate::duckdb::conversion::_helpers::expressions::step_calls::bigquery_step;
#[cfg(feature = "clickhouse")]
use crate::duckdb::conversion::_helpers::queries::clickhouse_steps::{
    clickhouse_step, clickhouse_step_settings,
};
use crate::duckdb::conversion::_helpers::queries::query::bigquery_order;

/// `writer`'s lowering of step `id` over operands of `types` (empty for a step of fixed types) as it converts it now, with the settings it needs by name, or `None` when the writer has none.
pub(in crate::duckdb) fn step_lowering(
    writer: &str,
    id: &str,
    types: &[SnowflakeType],
) -> Option<(String, BTreeMap<String, String>)> {
    if let Some(order) = SortOrder::named(id) {
        let term = match writer {
            "bigquery" => bigquery_order("{key}", order, false, None),
            #[cfg(feature = "clickhouse")]
            "clickhouse" => order.term("{key}"),
            #[cfg(feature = "databricks")]
            "databricks" => order.term("{key}"),
            _ => return None,
        };
        return Some((term, BTreeMap::new()));
    }
    let (lowering, settings): (String, &[(&str, &str)]) = match writer {
        "bigquery" => (bigquery_step(id, types)?, &[][..]),
        #[cfg(feature = "clickhouse")]
        "clickhouse" => (clickhouse_step(id, types)?, clickhouse_step_settings(id)),
        #[cfg(feature = "databricks")]
        "databricks" => (databricks_step(id, types)?, &[][..]),
        _ => return None,
    };
    let settings: BTreeMap<String, String> = settings
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    Some((lowering, settings))
}
