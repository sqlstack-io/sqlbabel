//! Result metadata, as the recorder writes it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_policy::policy::models::{EvidenceDialect, SessionValue};

/// The metadata file beside each recorded result. Unknown keys are rejected.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResultMetadata {
    /// The evidence format.
    pub format: u32,
    /// The case hash; also the file name.
    pub case_hash: String,
    /// Whether the warehouse returned rows or an error.
    pub outcome: RecordedOutcome,
    /// The recorder name and version.
    pub recorder: String,
    /// The warehouse client name and version.
    pub connector: String,
    /// SHA-256 of the warehouse query ID, as lower-case hex; the ID itself is never stored.
    pub query_id_sha256: Option<String>,
    /// The warehouse version.
    pub warehouse_version: String,
    /// The DuckDB version the case was prepared against.
    pub duckdb_version: String,
    /// When the result was recorded, in UTC, RFC 3339.
    pub recorded_at: String,
    /// The session parameters the result was recorded under.
    pub session_parameters: BTreeMap<String, SessionValue>,
    /// Each set and pinned parameter as the session reported it; absent before pinning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_parameters: Option<BTreeMap<String, Option<String>>>,
    /// SHA-256 of every session parameter as sorted `KEY=value` lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters_sha256: Option<String>,
    /// The result columns as the warehouse described them.
    pub columns: Vec<WarehouseColumn>,
    /// Rows returned.
    pub row_count: Option<u64>,
    /// SHA-256 of the Arrow IPC file, as lower-case hex.
    pub arrow_sha256: Option<String>,
    /// The warehouse error, for error outcomes.
    pub error: Option<RecordedFailure>,
    /// The warehouse recorded on, whose evidence profile reads the Arrow file; absent for Snowflake.
    #[serde(default, skip_serializing_if = "EvidenceDialect::is_snowflake")]
    pub source_dialect: EvidenceDialect,
    /// The result format the cells were decoded from, such as `ARROW_STREAM`; absent for the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_format: Option<String>,
    /// A clock case's readings of the warehouse's clock just before and after the query, and each column's precision; absent for every other case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<ClockReadings>,
}

/// The warehouse's clock read in separate statements on the query's connection just before and after it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClockReadings {
    /// Microseconds since 1970-01-01 00:00:00 UTC just before the query.
    pub before_micros: i64,
    /// Microseconds since 1970-01-01 00:00:00 UTC just after the query.
    pub after_micros: i64,
    /// Each result column's fractional-second digits, for a time or timestamp column; absent for the others and where the warehouse wrote none.
    pub precisions: Vec<Option<u8>>,
}

/// Whether the warehouse returned rows or an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordedOutcome {
    /// Rows, in the Arrow file.
    Rows,
    /// An error; there is no Arrow file.
    Error,
    /// Rows whose values were not kept: column types and the row count only, no Arrow file.
    Types,
    /// An effect case's statements ran; its receipt is beside the metadata, and there is no Arrow file.
    Effect,
}

/// An effect case's receipt, beside its metadata as `<hash>.effect.json`: the parts it ran, each statement's outcome, and each probe's rows before and after the statements.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectReceipt {
    /// The evidence format.
    pub format: u32,
    /// The case hash, the metadata's.
    pub case_hash: String,
    /// SHA-256 of the canonical JSON of the statements under test.
    pub statements_sha256: String,
    /// SHA-256 of the canonical JSON of the setup statements.
    pub setup_sha256: String,
    /// SHA-256 of the canonical JSON of the probes.
    pub state_sha256: String,
    /// SHA-256 of the canonical JSON of the session parameters.
    pub parameters_sha256: String,
    /// Each statement's outcome, in order.
    pub outcomes: Vec<StatementOutcome>,
    /// Each probe's rows, in the case's order.
    pub probes: Vec<ProbeReceipt>,
    /// How the names in the rows its statements returned were written, for a case recording them where the engine ran the case under names of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returned_normalisation: Option<ReturnedNormalisation>,
}

/// How a receipt writes the names in the rows statements returned, which the replay's rows are read the same way to compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnedNormalisation {
    /// In name columns, a whole cell or dot-separated part naming the schema the case ran in is `<case_schema>`, the catalog it ran in `<home_catalog>`, and a schema or catalog the case created the case's own `s<n>` or `c<n>`.
    CaseNames,
    /// As `CaseNames`, and in fact columns, as `FACT_ROW_COLUMNS` and `FACT_TEXT_COLUMNS` name them, each fact `LISTED_FACT_KEYS` names, an owner, a location or a time, written as it names, and every whole word naming the case's schema or catalogs written as its case name; every other fact compares as returned.
    CaseFacts,
}

/// What one effect statement did.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementOutcome {
    /// Done or raised.
    pub outcome: StatementResult,
    /// The rows a done statement affected, where the engine reports a count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affected_rows: Option<u64>,
    /// A done statement's command tag without its counts, such as `TRUNCATE TABLE`, where the engine reports one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The error a raised statement raised.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RecordedFailure>,
    /// The rows a done statement returned, in their Arrow file `<hash>.s<index>.arrow`, where the case records them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returned: Option<ProbeRows>,
    /// Whether the engine answered a done statement with no result set, as for `BEGIN`, in a case recording returned rows, so the receipt holds none for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_result_set: bool,
}

/// Whether an effect statement completed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatementResult {
    /// It completed.
    Done,
    /// It raised an error.
    Error,
}

/// One probe's rows before and after the statements, each in its own Arrow file `<hash>.p<index>.<before|after>.arrow`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeReceipt {
    /// Its rows after the setup.
    pub before: ProbeRows,
    /// Its rows after the statements.
    pub after: ProbeRows,
}

/// One reading of a probe: its columns, how many rows it held and the SHA-256 of their Arrow file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeRows {
    /// The columns as the engine described them, which a statement under test may change.
    pub columns: Vec<WarehouseColumn>,
    /// The rows read.
    pub row_count: u64,
    /// SHA-256 of the Arrow IPC file, as lower-case hex.
    pub arrow_sha256: String,
    /// The bytes the reading billed, where the warehouse bills its reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_billed: Option<u64>,
}

/// One result column as the warehouse client describes it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WarehouseColumn {
    /// The column name.
    pub name: String,
    /// The connector's numeric type code; Databricks has none.
    pub type_code: Option<i64>,
    /// The connector's type name, such as `FIXED` or `TEXT`, or a full type such as `ARRAY<INT>`.
    pub type_name: String,
    /// Precision, for numbers.
    pub precision: Option<i64>,
    /// Scale, for numbers and time types.
    pub scale: Option<i64>,
    /// Length, for text and binary.
    pub internal_size: Option<i64>,
    /// Whether NULL is allowed.
    pub nullable: Option<bool>,
    /// Whether the recorder proved this microsecond-held nanosecond column has no sub-µs digits.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sub_microsecond_checked: bool,
}

/// A warehouse error recorded as the case outcome.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedFailure {
    /// The warehouse error number.
    pub errno: Option<i64>,
    /// The SQLSTATE.
    pub sqlstate: Option<String>,
    /// The warehouse's message without its query ID; absent from results recorded before it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Why the error answers the recording's environment rather than the case's SQL, such as a setting, a permission, a memory limit or an engine fault; such a recording shows nothing about a conversion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
}

/// A loaded effect receipt and each probe's rows before and after the statements.
#[derive(Clone, Debug)]
pub struct LoadedReceipt {
    /// The receipt.
    pub receipt: EffectReceipt,
    /// Each probe's rows, before and after, in the receipt's order.
    pub probes: Vec<(RecordedResult, RecordedResult)>,
    /// The rows each statement returned, where the receipt records them, in statement order.
    pub returned: Vec<Option<RecordedResult>>,
}

/// A loaded, integrity-checked result.
#[derive(Clone, Debug)]
pub struct StoredResult {
    /// Its metadata.
    pub metadata: ResultMetadata,
    /// Its rows, absent for error and types outcomes.
    pub rows: Option<RecordedResult>,
}

/// The account's default session parameters, read from a session that sets none.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SessionDefaults {
    /// The evidence format.
    pub format: u32,
    /// The recorder name and version.
    pub recorder: String,
    /// When the defaults were read, in UTC, RFC 3339.
    pub recorded_at: String,
    /// Every session parameter's default value, by upper-case name.
    pub parameters: BTreeMap<String, String>,
    /// SHA-256 of `parameters` as sorted `KEY=value` lines.
    pub parameters_sha256: String,
    /// The fixture schema's effective defaults, by upper-case name; empty when not read.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fixture_schema: BTreeMap<String, String>,
}

/// The fields of a project-run recording's sidecar a comparison reads; other fields are ignored.
#[derive(Debug, Deserialize)]
pub(crate) struct RecordingSidecar {
    pub(crate) outcome: String,
    pub(crate) columns: Vec<WarehouseColumn>,
    pub(crate) row_count: Option<u64>,
    pub(crate) arrow_sha256: Option<String>,
}
