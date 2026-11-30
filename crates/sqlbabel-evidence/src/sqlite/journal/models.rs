//! A SQLite recording journal's lines, and what importing them did.

use serde::Deserialize;

use crate::cases::models::CaseBinding;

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
    /// For an effect case whose setup and probes succeeded: each statement's outcome and each probe's rows before and after them.
    #[serde(default)]
    pub effect: Option<JournalEffect>,
    /// The values the recorder bound to the statement's parameter markers, as the pending case gave them; it answers only a case with exactly these.
    #[serde(default)]
    pub bindings: Vec<CaseBinding>,
}

/// What an effect case's statements did and the state its probes read, as the engine answered.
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

/// One effect statement as the engine answered it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalStatement {
    /// `SUCCEEDED` or `FAILED`.
    pub state: String,
    /// The statement's leading keywords, such as `INSERT` or `CREATE TABLE`, for succeeded statements.
    #[serde(default)]
    pub command: Option<String>,
    /// `sqlite3_changes` after an INSERT, UPDATE or DELETE; absent for every other statement, for which SQLite counts none.
    #[serde(default)]
    pub affected_rows: Option<u64>,
    /// The rows a succeeded statement returned, for a case recording them.
    #[serde(default)]
    pub returned: Option<JournalProbe>,
    /// The error, for failed statements.
    #[serde(default)]
    pub error: Option<JournalFailure>,
}

/// One probe's rows as the engine returned them, cells as in [`JournalRow::rows`].
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalProbe {
    /// The result column names.
    pub columns: Vec<String>,
    /// The rows, each cell its storage class and value; NULL as null.
    pub rows: Vec<Vec<Option<String>>>,
    /// How many rows the engine returned.
    pub row_count: usize,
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
    /// Wrote a result with an engine error.
    Error,
    /// Wrote an effect receipt and its probe files.
    Effect,
    /// The case already has a result, left untouched.
    AlreadyRecorded,
    /// The case stays pending: the statement's answer is not a case outcome, for this reason.
    NotRecordable(String),
}
