pub(crate) struct PostgresTypeTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_type: Option<&'static str>,
}

/// A name called plainly, quoted and as an aggregate, and whether each call is window-only.
pub(crate) struct WindowOnlyTestCase {
    pub(crate) description: &'static str,
    pub(crate) name: &'static str,
    pub(crate) expected_window_only: [bool; 3],
}

/// A statement and the code of the refusal rule it meets, if any.
pub(crate) struct RefusalTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_code: Option<&'static str>,
}

/// A statement with the rule findings, code and message, PostgreSQL 18.6's reason gives.
pub(crate) struct RuleMessageTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_findings: &'static [(&'static str, &'static str)],
}
