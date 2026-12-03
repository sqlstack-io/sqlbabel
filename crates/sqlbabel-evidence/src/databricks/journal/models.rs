//! A Databricks recording journal's lines, and what importing them did.

use std::collections::BTreeMap;

use serde::Deserialize;

/// One statement of a Databricks recording journal, as the statement API answered it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalRow {
    /// The authored case's reference when it was recorded.
    pub key: String,
    /// The construct the case covers.
    pub construct: String,
    /// The suite the case belongs to.
    pub kind: String,
    /// The case hash the recording tool gave the case, which differs from SQLBabel's.
    pub case_hash: String,
    /// SHA-256 of the statement as sent, which names the case it answers.
    pub sql_sha256: String,
    /// SHA-256 of the statement ID.
    pub statement_id_sha256: String,
    /// When the answer arrived, in UTC, RFC 3339.
    pub recorded_at: String,
    /// `SUCCEEDED` or `FAILED`.
    pub state: String,
    /// The result columns, for succeeded statements.
    #[serde(default)]
    pub columns: Vec<JournalColumn>,
    /// The rows as the API wrote them: text cells, NULL as null.
    #[serde(default)]
    pub rows: Vec<Vec<Option<String>>>,
    /// The row count the API reported.
    #[serde(default)]
    pub row_count: Option<u64>,
    /// Whether the API returned fewer rows than the result held.
    #[serde(default)]
    pub truncated: bool,
    /// The error, for failed statements.
    #[serde(default)]
    pub error: Option<JournalFailure>,
    /// `ARROW_STREAM` for rows decoded from Arrow chunks, whose links no field holds; absent for JSON.
    #[serde(default)]
    pub result_format: Option<String>,
    /// For an effect case, whose setup and probes succeeded: each statement's outcome and each probe's rows before and after them.
    #[serde(default)]
    pub effect: Option<JournalEffect>,
    /// The client that ran the statements, such as the SQL connector whose one session an effect case needs; absent for the statement API.
    #[serde(default)]
    pub connector: Option<String>,
}

/// What an effect case's statements did and the state its probes read, as the statement API answered.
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
    /// The names the case ran under, which import writes as the case's own in its error messages and in the rows its statements return.
    #[serde(default)]
    pub names: Option<RunNames>,
}

/// The names one recording ran a case under, which import writes back as the case's own in the rows its statements returned.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunNames {
    /// The catalog the case ran in.
    pub home_catalog: String,
    /// The schema the case ran in, the recorder's prefix followed by its run and case number.
    pub schema: String,
    /// Each schema `s<n>` or catalog `c<n>` the case names, by that name, as the recorder created it: the case's schema followed by `_s<n>` or `_c<n>`.
    #[serde(default)]
    pub created: BTreeMap<String, String>,
}

/// One effect statement as the statement API answered it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalStatement {
    /// `SUCCEEDED` or `FAILED`.
    pub state: String,
    /// The statement's kind, such as `INSERT`, for succeeded statements.
    #[serde(default)]
    pub command: Option<String>,
    /// The affected rows the result reported, absent when it reported none.
    #[serde(default)]
    pub affected_rows: Option<u64>,
    /// The error, for failed statements.
    #[serde(default)]
    pub error: Option<JournalFailure>,
    /// The rows a succeeded statement returned, for a case recording them.
    #[serde(default)]
    pub returned: Option<JournalProbe>,
}

/// One probe's rows as the statement API returned them.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalProbe {
    /// The result columns.
    pub columns: Vec<JournalColumn>,
    /// The rows as text cells, NULL as null.
    pub rows: Vec<Vec<Option<String>>>,
    /// How many rows the API returned.
    pub row_count: usize,
}

/// One result column of a Databricks recording journal.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalColumn {
    /// The column name.
    pub name: String,
    /// The type's short name, such as `LONG`.
    pub type_name: String,
    /// The full type, such as `DECIMAL(10,2)`.
    pub type_text: String,
    /// Precision, for decimals.
    #[serde(default)]
    pub type_precision: Option<i64>,
    /// Scale, for decimals.
    #[serde(default)]
    pub type_scale: Option<i64>,
}

/// The error of a failed statement in a Databricks recording journal.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalFailure {
    /// The API's error code, such as `BAD_REQUEST`.
    pub error_code: Option<String>,
    /// The message, starting with the error class and holding the SQLSTATE.
    pub message: String,
    /// The SQLSTATE the server returned for the statement, which the recorder keeps because some messages name none.
    #[serde(default)]
    pub sqlstate: Option<String>,
}

/// What importing a Databricks recording journal did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    /// Results written with rows.
    pub rows: usize,
    /// Results written with a warehouse error.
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
    /// Wrote a result with a warehouse error.
    Error,
    /// Wrote an effect receipt.
    Effect,
    /// The case already has a result, left untouched.
    AlreadyRecorded,
    /// The case stays pending: the statement's answer is not a case outcome, for this reason.
    NotRecordable(String),
}
