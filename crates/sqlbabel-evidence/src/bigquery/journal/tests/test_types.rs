/// One journal line answering the test case, and what importing it writes.
pub(crate) struct ImportTestCase {
    pub(crate) description: &'static str,
    pub(crate) line: serde_json::Value,
    pub(crate) other_sql: Option<&'static str>,
    pub(crate) expected_counts: ImportCounts,
}

/// Results with rows, results with an error, lines recording no outcome, and lines no case's SQL matches.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ImportCounts {
    pub(crate) rows: usize,
    pub(crate) errors: usize,
    pub(crate) not_recordable: usize,
    pub(crate) unmatched: usize,
}
