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
    /// SHA-256 of the job ID; for an effect case, of its statements' job IDs, one per line. The ID itself is never stored.
    pub job_id_sha256: String,
    /// When the answer arrived, in UTC, RFC 3339.
    pub recorded_at: String,
    /// `SUCCEEDED` or `FAILED`.
    pub state: String,
    /// Bytes the job billed, which the recorder caps at zero; for an effect case, what its setup billed, capped per setup statement.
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
    /// For an effect case whose setup and probes succeeded: each statement's outcome and each probe's rows before and after them.
    #[serde(default)]
    pub effect: Option<JournalEffect>,
    /// For a clock case, BigQuery's own readings on either side of this query.
    #[serde(default)]
    pub clock: Option<JournalClock>,
}

/// Two separate `UNIX_MICROS(CURRENT_TIMESTAMP())` queries, in UTC.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalClock {
    /// The reading just before the query.
    pub before_micros: i64,
    /// The reading just after the query.
    pub after_micros: i64,
}

/// What an effect case's statements did and the state its probes read, as BigQuery answered.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalEffect {
    /// The hash of the pending case the recorder ran, which covers its setup, statements and probes.
    pub case_hash: String,
    /// Each statement's outcome, in order.
    pub statements: Vec<JournalStatement>,
    /// Each probe's rows after the setup, in the case's order.
    pub before: Vec<JournalProbe>,
    /// Each probe's rows after the statements, in the case's order.
    pub after: Vec<JournalProbe>,
}

/// One effect statement as the jobs API answered it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalStatement {
    /// `SUCCEEDED` or `FAILED`.
    pub state: String,
    /// The job's statement type, such as `INSERT` or `CREATE_TABLE`, for succeeded statements.
    #[serde(default)]
    pub command: Option<String>,
    /// `numDmlAffectedRows`, which the API reports for DML statements only.
    #[serde(default)]
    pub affected_rows: Option<u64>,
    /// Bytes the statement billed, which the recorder caps at 10 MB for each table it reads.
    pub bytes_billed: u64,
    /// How many tables BigQuery's dry run says the statement reads; a statement reading none is capped as one reading a table.
    #[serde(default)]
    pub tables_read: u64,
    /// The error, for failed statements.
    #[serde(default)]
    pub error: Option<JournalFailure>,
}

/// One probe's rows as the jobs API returned them, cells as in [`JournalRow::rows`].
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalProbe {
    /// The result columns.
    pub columns: Vec<JournalColumn>,
    /// The rows: text cells, NULL as null.
    pub rows: Vec<Vec<Option<String>>>,
    /// How many rows the API reported.
    pub row_count: usize,
    /// Bytes the probe billed, which the recorder caps per statement.
    pub bytes_billed: u64,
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
    /// Effect receipts written.
    pub effects: usize,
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
    /// An effect receipt was written.
    Effect,
    /// The case already had a result.
    AlreadyRecorded,
    /// The line records no outcome, for this reason.
    NotRecordable(String),
}
