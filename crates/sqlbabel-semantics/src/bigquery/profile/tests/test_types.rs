use crate::lineage::tests::test_types::ExpectedOutput;

pub(crate) struct BigqueryTypeTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_type: Option<&'static str>,
}

/// A BigQuery query and the lineage its outputs and rows must have.
pub(crate) struct BigqueryLineageTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_outputs: &'static [ExpectedOutput],
    pub(crate) expected_open_star: bool,
    pub(crate) expected_row_sources: &'static [&'static str],
    pub(crate) expected_rows_resolved: bool,
}

/// A query, the types its project declares, and the findings it must produce.
pub(crate) struct DeclaredTypesTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) declared_types: &'static [&'static str],
    pub(crate) expected_findings: &'static [(&'static str, &'static str, usize)],
}
