//! A writer's current lowering of a named step.

use crate::duckdb::conversion::_helpers::queries::clickhouse_steps::clickhouse_step;

/// `writer`'s lowering of step `id` as it converts it now, or `None` when the writer has none.
pub(in crate::duckdb) fn step_lowering(writer: &str, id: &str) -> Option<String> {
    match writer {
        "clickhouse" => clickhouse_step(id).map(str::to_owned),
        _ => None,
    }
}
