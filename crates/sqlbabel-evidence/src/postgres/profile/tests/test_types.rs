use sqlbabel_diagnostics::failures::models::ErrorKind;

/// A recorded PostgreSQL error's SQLSTATE and message, and the kind it is read as.
pub(crate) struct FailureKindTestCase {
    pub(crate) description: &'static str,
    pub(crate) sqlstate: &'static str,
    pub(crate) message: &'static str,
    pub(crate) expected_kind: Option<ErrorKind>,
}

/// Cells PostgreSQL wrote as a date or time type, and the values DuckDB holds for them, `None` where reading fails.
pub(crate) struct RecordedCellsTestCase {
    pub(crate) description: &'static str,
    pub(crate) type_name: &'static str,
    pub(crate) cells: &'static [&'static str],
    pub(crate) expected_values: Option<&'static [i64]>,
}
