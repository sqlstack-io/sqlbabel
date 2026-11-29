//! A SQLite recording journal's lines, and what importing them did.

use serde::Deserialize;

/// One statement of a SQLite recording journal, as the engine answered it.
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
    /// The result column names, for succeeded statements.
    #[serde(default)]
    pub columns: Vec<String>,
    /// The rows, each cell its storage class and value as `integer:42`, a real's value the shortest text that reads back exactly, a blob's in hex; NULL as null.
    #[serde(default)]
    pub rows: Vec<Vec<Option<String>>>,
    /// How many rows the statement returned, for succeeded statements; a journal holding fewer is incomplete.
    #[serde(default)]
    pub row_count: Option<usize>,
    /// The error, for failed statements.
    #[serde(default)]
    pub error: Option<JournalFailure>,
}

/// The error of a failed statement in a SQLite recording journal.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalFailure {
    /// The extended result code.
    pub code: i64,
    /// `sqlite3_errmsg`.
    pub message: String,
    /// `prepare` or `step`: whether the statement failed to compile or failed as it ran.
    pub phase: String,
}

/// What importing a SQLite recording journal did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    /// Results written with rows.
    pub rows: usize,
    /// Results written with an engine error.
    pub errors: usize,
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
    /// Wrote a result with an engine error.
    Error,
    /// The case already has a result, left untouched.
    AlreadyRecorded,
    /// The case stays pending: the statement's answer is not a case outcome, for this reason.
    NotRecordable(String),
}
