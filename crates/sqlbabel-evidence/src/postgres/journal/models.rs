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
    /// The case already has a result, left untouched.
    AlreadyRecorded,
    /// The case stays pending: the statement's answer is not a case outcome, for this reason.
    NotRecordable(String),
}
