//! `duckdb_evidence`: the DuckDB evidence profile, for the registry.

use crate::duckdb::profile::models::DuckdbEvidence;

/// The DuckDB evidence profile.
pub fn duckdb_evidence() -> &'static DuckdbEvidence {
    &DuckdbEvidence
}
