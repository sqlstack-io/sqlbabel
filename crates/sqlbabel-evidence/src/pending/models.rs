//! The pending case file the recorder reads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlbabel_policy::policy::models::SessionValue;

use crate::cases::models::{CaseBinding, ClockBound, EffectParts};

/// One case for the recorder to run, written as `<hash>.json`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PendingCase {
    /// The evidence format.
    pub format: u32,
    /// The case hash naming the result to write.
    pub case_hash: String,
    /// `<file>#<id>` of the authored case.
    pub case_reference: String,
    /// The source dialect.
    pub source_dialect: String,
    /// Session parameters to set before running the SQL.
    pub session_parameters: BTreeMap<String, SessionValue>,
    /// Pinned parameters to set as well; the recorder stores their effective values.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pinned_parameters: BTreeMap<String, SessionValue>,
    /// The SQL to run.
    pub source_sql: String,
    /// The DuckDB version the case is prepared against.
    pub duckdb_version: String,
    /// `Some(false)` for a typing case that records column types and the row count, no values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<bool>,
    /// `Some(true)` when Snowflake is expected to refuse to compile the SQL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compile_error: Option<bool>,
    /// `Some(true)` when the case expects Snowflake to raise an error (it is tagged `error`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_error: Option<bool>,
    /// Statements creating the case's project functions, run first in a scratch schema.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup_sql: Vec<String>,
    /// The case's setup statements, placeholders unsubstituted, run first in a fresh schema and session.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup: Vec<String>,
    /// An effect case's statements, its probes in the source engine's SQL, and the hashes its receipt names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<PendingEffect>,
    /// The values the recorder binds to the SQL's parameter markers, each by marker.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bindings: Vec<CaseBinding>,
    /// The clock bound of a query that reads the clock: the recorder reads the engine's clock just before and after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<ClockBound>,
}

/// What the recorder runs for an effect case after its setup: each probe, each statement, then each probe again.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PendingEffect {
    /// The statements under test, run in order, each alone.
    pub statements: Vec<String>,
    /// Each probe as a query in the source engine's SQL, in the case's order.
    pub probes: Vec<String>,
    /// Whether the recorder keeps the rows each statement returns.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub returning: bool,
    /// The hashes of the case's parts, which the receipt repeats.
    pub parts: EffectParts,
}

/// What `write_pending` did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PendingSummary {
    /// Pending files written.
    pub written: usize,
    /// Cases that already have a result.
    pub recorded: usize,
    /// Stale pending files removed.
    pub removed: usize,
}
