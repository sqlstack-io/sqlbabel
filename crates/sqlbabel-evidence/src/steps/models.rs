//! A step proof receipt and its mutations.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A mutation of the writer's lowering, which must give results other than DuckDB's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mutation {
    /// What it changes, such as `unsigned divisor`; unique within the receipt.
    pub name: String,
    /// The mutated lowering's file beside the receipt.
    pub lowering: String,
    /// Its SHA-256.
    pub lowering_sha256: String,
    /// Its results' file beside the receipt, one JSON row a line.
    pub results: String,
    /// Their SHA-256.
    pub results_sha256: String,
    /// The SHA-256 of its guard outcomes, `mutation-<k>.guards.jsonl`; empty for a step without guards.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub guards_sha256: String,
}

/// What one run of a step's proof showed: the step and writer, where it ran, and the hash of every file it wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepReceipt {
    /// [`RECEIPT_FORMAT`](crate::steps::constants::RECEIPT_FORMAT).
    pub format: String,
    /// The step id, such as `snowflake.divide`.
    pub step: String,
    /// The writer, such as `clickhouse`.
    pub writer: String,
    /// The warehouse engine and version the writer's lowering ran on.
    pub engine: String,
    /// The session settings it ran under.
    pub settings: BTreeMap<String, String>,
    /// The SHA-256 of the inputs file.
    pub inputs_sha256: String,
    /// The SHA-256 of the writer's lowering.
    pub lowering_sha256: String,
    /// The SHA-256 of the step's DuckDB lowering, as its block wrote it over the operands' names.
    pub duckdb_lowering_sha256: String,
    /// For each pinned DuckDB version, the SHA-256 of its results file `duckdb-<version>.jsonl`.
    pub duckdb: BTreeMap<String, String>,
    /// The SHA-256 of the writer's results.
    pub writer_results_sha256: String,
    /// The mutations of the writer's lowering.
    pub mutations: Vec<Mutation>,
    /// Each guard of the step by name, with the message its lowering raises; empty for a step without guards.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub guards: BTreeMap<String, String>,
    /// The SHA-256 of the guard rows file, [`GUARDS_FILE`](crate::steps::constants::GUARDS_FILE).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub guard_rows_sha256: String,
    /// For each pinned DuckDB version, the SHA-256 of its guard outcomes `duckdb-<version>.guards.jsonl`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub duckdb_guards: BTreeMap<String, String>,
    /// The SHA-256 of the writer's guard outcomes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub writer_guards_sha256: String,
    /// Each query the warehouse ran, in run order, when its engine names its runs; empty for a local engine.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<WarehouseRun>,
    /// The SHA-256 of this receipt written without this field, as [`serde_json::to_string`] writes it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub receipt_sha256: String,
}

/// One query a warehouse ran for a proof, as its runner recorded it in [`RUNS_FILE`](crate::steps::constants::RUNS_FILE).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarehouseRun {
    /// The query's file, such as `mutation-0.guard-3.run.sql`.
    pub query: String,
    /// The SHA-256 of its BigQuery job ID or Databricks statement ID, which the warehouse's own history lists.
    pub id_sha256: String,
    /// Whether the warehouse answered it from a result cache, or `None` when its history did not say.
    pub cached: Option<bool>,
}

/// A step a writer refuses by name instead of proving it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepRefusal {
    /// The step id.
    pub step: String,
    /// Why the writer cannot lower it, as its refusal names it.
    pub reason: String,
}

/// A writer's `refusals.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepRefusals {
    /// Each refused step, once.
    #[serde(default)]
    pub refusal: Vec<StepRefusal>,
}

/// What a prover ran for one step and writer, from which [`sealed`](crate::steps::main::sealed::sealed) writes the receipt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProofRun {
    /// The step id.
    pub step: String,
    /// The writer.
    pub writer: String,
    /// Each pinned DuckDB version, which must each have run the step's DuckDB lowering.
    pub duckdb: Vec<String>,
    /// The name of each mutation, in order: mutation `k` is `mutation-<k>.sql` with results `mutation-<k>.jsonl`.
    pub mutations: Vec<String>,
    /// The warehouse engine and version the writer's lowering and mutations ran on; empty until they run.
    #[serde(default)]
    pub engine: String,
    /// The session settings they ran under.
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
    /// Each guard of the step by name, with the message its lowering raises.
    #[serde(default)]
    pub guards: BTreeMap<String, String>,
}

/// What a writer's proof of a step must have proven to count now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepLowering {
    /// The writer's lowering of the step.
    pub writer: String,
    /// The settings the writer's lowering runs under.
    pub settings: BTreeMap<String, String>,
    /// The step's DuckDB lowering, as its block writes it over the operands' names.
    pub duckdb: String,
    /// Each guard of the step by name, with the message its lowering raises.
    pub guards: BTreeMap<String, String>,
}

/// One row of a step proof's guard rows: the guard it must fire, or none for a near miss that must not raise, and its operands' values.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuardRow {
    /// The guard the row fires, or `None` for a row that must give a value.
    pub guard: Option<String>,
    /// Each operand's value as text, or `None` for NULL.
    pub row: Vec<Option<String>>,
}

/// What one guard row gave on one engine: a value, or a raise of a named guard or of anything else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
pub enum GuardOutcome {
    /// The row's one result, as text or NULL.
    Value(Option<String>),
    /// The guard of this name raised, or `None` for an error that raises no guard's message.
    Raised(Option<String>),
}
