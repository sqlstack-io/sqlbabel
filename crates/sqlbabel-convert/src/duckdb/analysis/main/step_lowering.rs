//! A writer's current lowering of a named step and the settings it runs under, which a step proof must have proven.

use std::collections::BTreeMap;

/// `writer`'s lowering of step `id` as it converts it now, with the settings it needs by name, or `None` when the writer has none.
pub fn step_lowering(
    writer: &str,
    id: &str,
    types: &[sqlbabel_semantics::snowflake::typing::models::SnowflakeType],
) -> Option<(String, BTreeMap<String, String>)> {
    crate::duckdb::conversion::main::_step_lowering::step_lowering(writer, id, types)
}
