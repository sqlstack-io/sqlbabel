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
    pub(crate) expected_effects: usize,
    pub(crate) expected_pending: usize,
    /// Whether the receipt reads back with the case's part hashes.
    pub(crate) expected_receipt: bool,
}
