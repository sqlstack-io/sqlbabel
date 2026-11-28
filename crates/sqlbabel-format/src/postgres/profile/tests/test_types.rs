//! Test case types of the postgres format tests.

use crate::format::tests::test_types::Departure;

/// A generated, deeply nested query, and the refusal it gets, if any.
pub(crate) struct DeepSqlTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: fn() -> String,
    /// The start of the refusal reason; `None` when the query is laid out.
    pub(crate) expected_refusal: Option<&'static str>,
}

/// One dialect of the format corpus with its expected formatted and refused counts.
pub(crate) struct FormatCorpusTestCase {
    pub(crate) description: &'static str,
    pub(crate) dialect: &'static str,
    pub(crate) expected_formatted: usize,
    pub(crate) expected_refused: usize,
    /// Corpus queries whose SQLBabel outcome deliberately differs from SQLClean's.
    pub(crate) departures: &'static [Departure],
}

/// One query formatted through `format_sql`, with its laid-out SQL or refusal reason.
pub(crate) struct FormatSqlTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) dialect: crate::format::models::FormatDialect,
    pub(crate) line_width: Option<usize>,
    /// The laid-out SQL, or the reason it is refused.
    pub(crate) expected_outcome: Result<&'static str, &'static str>,
}

/// A statement PostgreSQL 18.6 was recorded on, with the syntax error it reported, if any.
pub(crate) struct PostgresReceiptTestCase {
    /// The statement, as recorded.
    pub(crate) description: &'static str,
    /// The recorded message and one-based character position of PostgreSQL's syntax error.
    pub(crate) expected_rejection: Option<(&'static str, usize)>,
}
