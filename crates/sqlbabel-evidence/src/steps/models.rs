//! A step proof receipt and its mutations.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::steps::types::CurrentClasses;

/// The previous inputs and the reason a new proof supersedes them.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProofRevision {
    pub(crate) supersedes: String,
    pub(crate) reason: String,
}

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
    /// For a typed step, the member of its type class this proof runs; `None` for a step of fixed types.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<ClassMember>,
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
    /// For a typed step, the member of its type class the run proves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<ClassMember>,
}

/// The member of a typed step's type class one proof runs, and the class it belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassMember {
    /// The member's `(precision, scale)` of each operand and then of the result.
    pub types: Vec<(u8, u8)>,
    /// The SHA-256 of the class key.
    pub key_sha256: String,
    /// The SHA-256 of the class's sorted members, as [`serde_json::to_string`] writes them.
    pub members_sha256: String,
}

/// One type class of a typed step for a writer, as the step's and the writer's lowerings give it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepClass {
    /// The SHA-256 of its key.
    pub key_sha256: String,
    /// Each member a proof of the class runs, in order: its types, operands then result, and what its proof must have proven.
    pub members: Vec<(Vec<(u8, u8)>, StepLowering)>,
    /// The operand types of every tuple of the class, each as a site names them: `number(8,2),number(10,0)`.
    pub sites: std::collections::BTreeSet<String>,
}

/// One line of a typed step's [`SITES_FILE`](crate::steps::constants::SITES_FILE): operand types a site names, and the proven class they fall in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassSite {
    /// The operand types, as `number(8,2),number(10,0)`.
    pub types: String,
    /// The class's directory.
    pub class: String,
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

/// Where a typed step's proof directory keeps one type class, from [`class_layout`](crate::steps::main::class_layout::class_layout).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassLayout {
    /// The class's directory, `steps/<writer>/<step>/<dir>/`.
    pub dir: String,
    /// The SHA-256 of the class key.
    pub key_sha256: String,
    /// Each member's directory in the class's and what its receipt names, in member order.
    pub members: Vec<(String, ClassMember)>,
}

/// What the steps' and writers' lowerings give now, which every proof must match.
#[derive(Clone, Copy, Debug)]
pub struct CurrentSteps<F = fn(&str, &str) -> Option<StepLowering>> {
    /// A writer's lowering of a step of fixed types, or `None` when it has none.
    pub lowering: F,
    /// A writer's type classes of a typed step, or `None` for a step of fixed types; empty when the writer lowers no tuple of it.
    pub classes: CurrentClasses,
    /// The proof directories a writer lists as proven for a typed step, whose sites it lowers without marking them unverified.
    pub listed: fn(&str, &str) -> Vec<String>,
}
