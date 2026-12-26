//! Read a closed setup and the query that consumes it as one DuckDB query, for any writer.

use crate::duckdb::analysis::_helpers::catalogue::catalogue_query;
use crate::duckdb::analysis::_helpers::in_memory::snapshot_query;

/// The query that reads an in-memory snapshot or a catalogue the setup builds, without running the setup.
pub fn closed_query(setup: &str, sql: &str) -> Option<String> {
    if setup.starts_with("ATTACH ")
        && let Some(query) = snapshot_query(setup, sql)
    {
        return Some(query);
    }
    catalogue_query(setup, sql)
}
