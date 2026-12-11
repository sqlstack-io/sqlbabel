//! A ClickHouse recording journal's lines, and what importing them did.

use serde::Deserialize;

/// One statement of a ClickHouse recording journal, as the server answered it.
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
    /// The rows as text cells, NULL as null: strings as the server wrote them, other JSON values as Python's `json.dumps` writes them.
    #[serde(default)]
    pub rows: Vec<Vec<Option<String>>>,
    /// How many rows the server returned, for succeeded statements; a journal holding fewer is incomplete.
    #[serde(default)]
    pub row_count: Option<usize>,
    /// The error, for failed statements.
    #[serde(default)]
    pub error: Option<JournalFailure>,
}

/// One result column of a ClickHouse recording journal.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalColumn {
    /// The column name.
    pub name: String,
    /// The type as the server names it, such as `Nullable(Decimal(9, 2))`.
    pub type_name: String,
}

/// The error of a failed statement in a ClickHouse recording journal.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalFailure {
    /// The error code, such as 153.
    pub code: i64,
    /// The code's name, such as `ILLEGAL_DIVISION`; empty when the server named none.
    pub name: String,
    /// The message without its code, scope and version.
    pub message: String,
}

/// What importing a ClickHouse recording journal did.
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
