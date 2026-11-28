use sqlbabel_diagnostics::failures::models::ErrorKind;

/// A recorded PostgreSQL error's SQLSTATE and message, and the kind it is read as.
pub(crate) struct FailureKindTestCase {
    pub(crate) description: &'static str,
    pub(crate) sqlstate: &'static str,
    pub(crate) message: &'static str,
    pub(crate) expected_kind: Option<ErrorKind>,
}
