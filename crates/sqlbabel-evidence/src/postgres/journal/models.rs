//! A PostgreSQL recording journal's lines, and what importing them did.

use serde::Deserialize;

/// One statement of a PostgreSQL recording journal, as the server answered it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalRow {
    /// The authored case's reference when it was recorded.
    pub key: String,
    /// The construct the case covers.
    pub construct: String,
    /// SHA-256 of the statement as sent, which names the case it answers.
    pub sql_sha256: String,
    /// When the answer arrived, in UTC, RFC 3339.
    pub recorded_at: String,
    /// `SUCCEEDED` or `FAILED`.
    pub state: String,
    /// The result columns, for succeeded statements.
    #[serde(default)]
    pub columns: Vec<JournalColumn>,
    /// The rows as the server wrote them: text cells, NULL as null.
    #[serde(default)]
    pub rows: Vec<Vec<Option<String>>>,
    /// How many rows the server returned, for succeeded statements; a journal holding fewer is incomplete.
    #[serde(default)]
    pub row_count: Option<usize>,
    /// The error, for failed statements.
    #[serde(default)]
    pub error: Option<JournalFailure>,
    /// For an effect case, whose setup and probes succeeded: each statement's outcome and each probe's rows before and after them.
    #[serde(default)]
    pub effect: Option<JournalEffect>,
    /// For a clock case: the server's clock read in separate statements just before and after the query.
    #[serde(default)]
    pub clock: Option<JournalClock>,
}

/// The server's `clock_timestamp()` read just before and after a clock case's query, as microseconds since 1970-01-01 00:00:00 UTC.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalClock {
    /// The reading just before the query.
    pub before_micros: i64,
    /// The reading just after the query.
    pub after_micros: i64,
}

/// What an effect case's statements did and the state its probes read, as the server answered.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalEffect {
    /// The hash of the pending case the recorder ran, which covers its setup, statements, probes and session parameters.
    pub case_hash: String,
    /// Each statement's outcome, in order.
    pub statements: Vec<JournalStatement>,
    /// Each probe's rows after the setup, in the case's order.
    pub before: Vec<JournalProbe>,
    /// Each probe's rows after the statements, in the case's order.
    pub after: Vec<JournalProbe>,
}

/// One effect statement as the server answered it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalStatement {
    /// `SUCCEEDED` or `FAILED`.
    pub state: String,
    /// The command tag without its counts, such as `INSERT` or `CREATE TABLE`, for succeeded statements.
    #[serde(default)]
    pub command: Option<String>,
    /// The affected rows `PQcmdTuples` reported, absent when it reported none.
    #[serde(default)]
    pub affected_rows: Option<u64>,
    /// The rows a succeeded statement returned, for a case recording them.
    #[serde(default)]
    pub returned: Option<JournalProbe>,
    /// Whether the server answered a succeeded statement with no result set, as for `BEGIN` or `DECLARE`, so a case recording returned rows has none to record for it.
    #[serde(default)]
    pub no_result_set: bool,
    /// The error, for failed statements.
    #[serde(default)]
    pub error: Option<JournalFailure>,
}

/// One probe's rows as the server returned them.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalProbe {
    /// The result columns.
    pub columns: Vec<JournalColumn>,
    /// The rows as text cells, NULL as null.
    pub rows: Vec<Vec<Option<String>>>,
    /// How many rows the server returned.
    pub row_count: usize,
}

/// One result column of a PostgreSQL recording journal.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalColumn {
    /// The column name.
    pub name: String,
    /// The type as `pg_type.typname` in upper case with its modifier, such as `NUMERIC(10,2)`.
    pub type_name: String,
    /// The type as `format_type` writes it, such as `numeric(10,2)`.
    pub type_text: String,
}

/// The error of a failed statement in a PostgreSQL recording journal.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalFailure {
    /// The SQLSTATE.
    pub sqlstate: String,
    /// The primary message.
    pub message: String,
}

/// What importing a PostgreSQL recording journal did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    /// Results written with rows.
    pub rows: usize,
    /// Results written with a server error.
    pub errors: usize,
    /// Effect receipts written.
    pub effects: usize,
    /// Statements whose case already has a result, left untouched.
    pub already_recorded: usize,
    /// Statements answering no pending case.
    pub unmatched: usize,
    /// Cases left pending, with why their statement's answer is not a case outcome.
    pub not_recordable: Vec<(String, String)>,
}

/// What importing one journal statement did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowImport {
    /// Wrote a result with rows.
    Rows,
    /// Wrote a result with a server error.
    Error,
    /// Wrote an effect receipt.
    Effect,
    /// The case already has a result, left untouched.
    AlreadyRecorded,
    /// The case stays pending: the statement's answer is not a case outcome, for this reason.
    NotRecordable(String),
}
