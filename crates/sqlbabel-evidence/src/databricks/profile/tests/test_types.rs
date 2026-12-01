use sqlbabel_diagnostics::failures::models::ErrorKind;

/// A recorded Databricks error message and the kind verify reads it as.
pub(crate) struct FailureKindTestCase {
    pub(crate) description: &'static str,
    pub(crate) message: Option<&'static str>,
    pub(crate) expected_kind: Option<ErrorKind>,
}

/// A DuckDB error replayed against a recorded USER_RAISED_EXCEPTION, and whether verify counts it as the same error.
pub(crate) struct UserRaisedTestCase {
    pub(crate) description: &'static str,
    pub(crate) error: &'static str,
    pub(crate) expected_agrees: bool,
}

/// A recorded Databricks result type and the type a conversion must claim for it.
pub(crate) struct ClaimableTypeTestCase {
    pub(crate) description: &'static str,
    pub(crate) recorded: &'static str,
    pub(crate) expected_claim: &'static str,
}
