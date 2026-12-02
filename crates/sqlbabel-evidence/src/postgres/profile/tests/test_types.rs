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

/// Cells PostgreSQL wrote as a JSON or array type, which are read as the text PostgreSQL wrote.
pub(crate) struct RecordedTextTestCase {
    pub(crate) description: &'static str,
    pub(crate) type_name: &'static str,
    pub(crate) cells: &'static [&'static str],
    pub(crate) expected_texts: &'static [&'static str],
}

/// A `time with time zone` column PostgreSQL wrote and the text a replay wrote for it, and whether they match.
pub(crate) struct ReplayedTimetzTestCase {
    pub(crate) description: &'static str,
    pub(crate) cells: &'static [&'static str],
    pub(crate) replayed: &'static [&'static str],
    pub(crate) expected_match: bool,
}

/// Cells PostgreSQL wrote as a numeric type, and whether they are held as a decimal rather than as their text.
pub(crate) struct NumericCellsTestCase {
    pub(crate) description: &'static str,
    pub(crate) type_name: &'static str,
    pub(crate) cells: &'static [&'static str],
    pub(crate) expected_decimal: bool,
}
