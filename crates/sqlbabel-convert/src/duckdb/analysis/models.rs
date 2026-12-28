//! A local setup and the query that reads it, resolved without executing the setup.

use crate::duckdb::analysis::_helpers::catalogue::catalogue_query;
use crate::duckdb::analysis::_helpers::in_memory::snapshot_query;

/// A closed input resolved to one query, with its catalogue step when it is not a snapshot.
#[derive(Debug)]
pub struct ClosedQuery {
    /// The read-only DuckDB query the writer converts.
    pub sql: String,
    /// The registered family whose setup and read matched together.
    pub step: Option<&'static str>,
}

impl ClosedQuery {
    /// Resolve a snapshot before trying a catalogue in the same local database.
    pub fn bind(setup: &str, read: &str) -> Option<Self> {
        if setup.starts_with("ATTACH ")
            && let Some(sql) = snapshot_query(setup, read)
        {
            return Some(Self { sql, step: None });
        }
        let (id, sql) = catalogue_query(setup, read)?;
        Some(Self {
            sql,
            step: Some(id),
        })
    }
}
