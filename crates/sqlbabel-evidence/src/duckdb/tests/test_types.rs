//! Table rows of the reverse verify tests.

use crate::duckdb::tests::helpers::FixedConversion;

/// One DuckDB case, the conversion recorded and the one verified, BigQuery's answer, and the verdict expected.
pub(crate) struct ReverseTestCase {
    /// What the row shows.
    pub description: &'static str,
    /// The case's DuckDB query.
    pub query: &'static str,
    /// The conversion whose pending file BigQuery answered.
    pub recorded: FixedConversion,
    /// The conversion verify judges.
    pub verified: FixedConversion,
    /// BigQuery's journal fields, `None` when nothing is recorded.
    pub answer: Option<serde_json::Value>,
    /// The verdict's tag: `passed`, `failed`, `pending` or `diverged`.
    pub expected_verdict: &'static str,
    /// Whether DuckDB's and BigQuery's errors agree.
    pub expected_errors_agree: bool,
    /// Recordings no current conversion names.
    pub expected_unreferenced: usize,
}
