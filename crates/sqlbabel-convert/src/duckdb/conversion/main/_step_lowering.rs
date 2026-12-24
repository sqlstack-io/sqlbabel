//! A writer's current lowering of a named step and the settings it runs under.

use std::collections::BTreeMap;

use crate::duckdb::conversion::_helpers::queries::clickhouse_steps::{
    clickhouse_step, clickhouse_step_settings,
};

/// `writer`'s lowering of step `id` as it converts it now, with the settings it needs by name, or `None` when the writer has none.
pub(in crate::duckdb) fn step_lowering(
    writer: &str,
    id: &str,
) -> Option<(String, BTreeMap<String, String>)> {
    let (lowering, settings) = match writer {
        "clickhouse" => (clickhouse_step(id)?, clickhouse_step_settings(id)),
        _ => return None,
    };
    let settings: BTreeMap<String, String> = settings
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    Some((lowering.to_owned(), settings))
}
