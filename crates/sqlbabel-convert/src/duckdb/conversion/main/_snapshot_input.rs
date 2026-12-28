//! Snapshot and catalogue binders evaluate their setup instead of reading it at runtime.

use crate::duckdb::conversion::_helpers::support::open_input::input_open;

/// Do not consult the setup when translating for arbitrary input rows.
pub(in crate::duckdb) fn snapshot_input(bind: impl FnOnce() -> Option<String>) -> Option<String> {
    if input_open() { None } else { bind() }
}
