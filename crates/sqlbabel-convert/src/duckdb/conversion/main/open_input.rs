//! Converting as if a query's closed inputs held any rows of their types.

use crate::duckdb::conversion::_helpers::support::open_input::opened;

/// Runs `convert` so that every DuckDB writer translates the query's inline input rows, and a setup's closed tables, as any rows of their types, reading no value, nullness, order or size from them. A conversion that relied on the fixture's own rows is refused instead; the route report measures open-input credit this way.
pub fn open_input<T>(convert: impl FnOnce() -> T) -> T {
    opened(convert)
}
