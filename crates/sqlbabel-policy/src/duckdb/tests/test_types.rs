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

/// A name looked up among the DuckDB known differences and the title it must find.
pub(crate) struct LookupTestCase {
    pub(crate) description: &'static str,
    pub(crate) name: &'static str,
    pub(crate) expected_title: Option<&'static str>,
}

/// A check over every DuckDB known difference and the findings it must report.
pub(crate) struct EntryCheckTestCase {
    pub(crate) description: &'static str,
    pub(crate) findings: fn() -> Vec<String>,
    pub(crate) expected_findings: &'static [&'static str],
}

/// A count read from a known difference's details and the value it must have.
pub(crate) struct DetailCountTestCase {
    pub(crate) description: &'static str,
    pub(crate) count: fn() -> (usize, usize),
    pub(crate) expected_count: (usize, usize),
}
