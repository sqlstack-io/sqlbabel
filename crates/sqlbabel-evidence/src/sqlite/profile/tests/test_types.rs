use sqlbabel_diagnostics::failures::models::ErrorKind;

/// A recorded SQLite error's result code and message, and the kind it is read as.
pub(crate) struct FailureKindTestCase {
    pub(crate) description: &'static str,
    pub(crate) code: i64,
    pub(crate) message: &'static str,
    pub(crate) expected_kind: Option<ErrorKind>,
}

/// Stored cells of a column recorded as `type_name`, and the values they read as, `None` where reading fails.
pub(crate) struct StoredCellsTestCase {
    pub(crate) description: &'static str,
    pub(crate) type_name: &'static str,
    pub(crate) cells: &'static [Option<&'static str>],
    pub(crate) expected_values: Option<&'static [&'static str]>,
}
