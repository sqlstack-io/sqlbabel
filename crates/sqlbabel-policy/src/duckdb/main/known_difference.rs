//! `known_difference`: one known difference of the DuckDB → BigQuery policy by its divergence name.

use crate::duckdb::constants::KNOWN_DIFFERENCES;
use crate::known_differences::models::KnownDifference;

/// The entry describing the DuckDB divergence `name`, such as `case_mapping`, if there is one.
pub fn known_difference(name: &str) -> Option<&'static KnownDifference> {
    KNOWN_DIFFERENCES.iter().find(|entry| entry.name == name)
}
