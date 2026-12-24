//! A writer's current lowering of a named step, which a step proof must have proven.

/// `writer`'s lowering of step `id` as it converts it now, or `None` when the writer has none.
pub fn step_lowering(writer: &str, id: &str) -> Option<String> {
    crate::duckdb::conversion::main::_step_lowering::step_lowering(writer, id)
}
