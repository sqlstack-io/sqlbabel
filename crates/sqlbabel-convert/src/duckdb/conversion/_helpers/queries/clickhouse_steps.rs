//! How ClickHouse lowers each named step it proves, over the reader's VARIANT values held as canonical JSON text; `{name}` stands for the operand of that name.

/// ClickHouse's lowering of step `id`, or `None` when it has none.
pub(crate) fn clickhouse_step(id: &str) -> Option<&'static str> {
    match id {
        _ => None,
    }
}
