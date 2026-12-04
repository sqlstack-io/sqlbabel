use crate::results::models::ClockReadings;

/// One PostgreSQL error answering a statement, and the SQLSTATE it records as the statement's outcome, `None` when it is no outcome.
pub(crate) struct RecordedFailureTestCase {
    pub(crate) description: &'static str,
    pub(crate) sqlstate: &'static str,
    pub(crate) expected_recorded: Option<&'static str>,
}

/// One effect journal import: how many statement outcomes the journal line holds, and what importing it wrote.
pub(crate) struct EffectImportTestCase {
    pub(crate) description: &'static str,
    /// Statement outcomes in the journal line for the case's one statement.
    pub(crate) outcomes: usize,
    /// Whether the line names its own pending case's hash, else the other case's.
    pub(crate) own_hash: bool,
    /// The line declaring that the case records the rows its statement returns, empty when it does not.
    pub(crate) returning: &'static str,
    /// The rows the line says the statement returned, as JSON, `null` for none.
    pub(crate) returned: &'static str,
    /// Whether the line says the server answered the statement with no result set.
    pub(crate) no_result_set: bool,
    pub(crate) expected_effects: usize,
    pub(crate) expected_pending: usize,
    /// Whether the receipt reads back with the case's part hashes.
    pub(crate) expected_receipt: bool,
}

/// A column's type text, and the fractional-second digits a clock bound reads in it.
pub(crate) struct ClockPrecisionTestCase {
    pub(crate) description: &'static str,
    pub(crate) type_text: &'static str,
    pub(crate) expected_precision: Option<u8>,
}

/// A journal line's clock readings answering a case with or without a clock bound, and what importing reads from them.
pub(crate) struct ClockReadingsTestCase {
    pub(crate) description: &'static str,
    /// Whether the pending case has a clock bound.
    pub(crate) clock: bool,
    /// The readings before and after the query in the journal line, if it has them.
    pub(crate) readings: Option<(i64, i64)>,
    /// The readings with the line's column precisions, or why the line holds none a result can keep.
    pub(crate) expected_readings: Result<Option<ClockReadings>, &'static str>,
}
