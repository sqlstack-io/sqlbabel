use crate::policy::models::Policy;

/// One fact of the compiled-in DuckDB policy, read as text, and the value it must have.
pub(crate) struct PolicyFactTestCase {
    pub(crate) description: &'static str,
    pub(crate) fact: fn(&Policy) -> String,
    pub(crate) expected_fact: &'static str,
}

/// A DuckDB DECIMAL type and whether it compares equal to BigQuery's NUMERIC.
pub(crate) struct DecimalTestCase {
    pub(crate) description: &'static str,
    pub(crate) duckdb_type: &'static str,
    pub(crate) expected_match: bool,
}
