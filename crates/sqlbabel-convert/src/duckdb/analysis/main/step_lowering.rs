//! A writer's current lowering of a named step, which a step proof must have proven.

use crate::duckdb::conversion::_helpers::queries::clickhouse_steps::clickhouse_step;

/// `writer`'s lowering of step `id` as it converts it now, or `None` when the writer has none.
pub fn step_lowering(writer: &str, id: &str) -> Option<String> {
    match writer {
        "clickhouse" => clickhouse_step(id).map(str::to_owned),
        _ => None,
    }
}
