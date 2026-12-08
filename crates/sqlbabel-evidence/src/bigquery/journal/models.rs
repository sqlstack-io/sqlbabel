//! A BigQuery recording journal's lines, and what importing them did.

use serde::Deserialize;

/// One statement of a BigQuery recording journal, as the jobs API answered it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalRow {
    /// The authored case's reference when it was recorded.
    pub key: String,
    /// SHA-256 of the statement as sent, which names the case it answers.
    pub sql_sha256: String,
    /// When the answer arrived, in UTC, RFC 3339.
    pub recorded_at: String,
    /// `SUCCEEDED` or `FAILED`.
    pub state: String,
    /// Bytes the job billed, which the recorder caps at zero.
    pub bytes_billed: u64,
    /// The result columns, for succeeded statements.
    #[serde(default)]
    pub columns: Vec<JournalColumn>,
    /// The rows as the API wrote them: text cells, NULL as null.
    #[serde(default)]
    pub rows: Vec<Vec<Option<String>>>,
    /// The row count the API reported.
    #[serde(default)]
    pub row_count: Option<usize>,
    /// The error, for failed statements.
    #[serde(default)]
    pub error: Option<JournalFailure>,
}

/// One result column: its name and its type as the result schema writes it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalColumn {
    /// The column name.
    pub name: String,
    /// The GoogleSQL type, such as `INT64` or `ARRAY<STRING>`.
    #[serde(rename = "type")]
    pub type_name: String,
}

/// An error the jobs API answered with.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalFailure {
    /// The API's reason, such as `invalidQuery`, or `dryRun` for an error the dry run raised.
    pub reason: String,
    /// The message, the project's name already replaced.
    pub message: String,
}

/// What importing journals wrote and left.
#[derive(Clone, Debug, Default)]
pub struct ImportSummary {
    /// Results with rows written.
    pub rows: usize,
    /// Results with an error written.
    pub errors: usize,
    /// Cases already recorded, left as they are.
    pub already_recorded: usize,
    /// Journal lines no pending case's SQL matches.
    pub unmatched: usize,
    /// Cases a line answers that it records no outcome for, with why.
    pub not_recordable: Vec<(String, String)>,
}

/// What one journal line did for one case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RowImport {
    /// A result with rows was written.
    Rows,
    /// A result with an error was written.
    Error,
    /// The case already had a result.
    AlreadyRecorded,
    /// The line records no outcome, for this reason.
    NotRecordable(String),
}
