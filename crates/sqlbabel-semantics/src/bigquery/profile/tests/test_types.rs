pub(crate) struct BigqueryTypeTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_type: Option<&'static str>,
}

/// A query, the types its project declares, and the findings it must produce.
pub(crate) struct DeclaredTypesTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) declared_types: &'static [&'static str],
    pub(crate) expected_findings: &'static [(&'static str, &'static str, usize)],
}
