//! The step proof receipt's format and the files beside it.

/// The format a step proof receipt declares.
pub const RECEIPT_FORMAT: &str = "sqlbabel-step-proof/1";
/// The receipt in a step proof's directory, `steps/<writer>/<step>/`.
pub const RECEIPT_FILE: &str = "receipt.json";
/// The generated inputs, one JSON row a line.
pub const INPUTS_FILE: &str = "inputs.jsonl";
/// The writer's lowering, as it ran.
pub const LOWERING_FILE: &str = "lowering.sql";
/// The step's DuckDB lowering over its operands' names, as the DuckDB runs computed it.
pub const DUCKDB_LOWERING_FILE: &str = "duckdb.sql";
/// The writer's results on the warehouse, one JSON row a line, in input order.
pub const WRITER_RESULTS_FILE: &str = "writer.jsonl";
/// How many mutations of its own lowering a proof must show failing.
pub const MIN_MUTATIONS: usize = 3;
/// The steps a writer refuses by name, in `steps/<writer>/`.
pub const REFUSALS_FILE: &str = "refusals.toml";
/// The guard rows, one [`GuardRow`](crate::steps::models::GuardRow) a line, each run alone; a proof of a step with guards needs one.
pub const GUARDS_FILE: &str = "guards.jsonl";
/// The writer's guard outcomes, one [`GuardOutcome`](crate::steps::models::GuardOutcome) a line, in guard-row order.
pub const WRITER_GUARDS_FILE: &str = "writer.guards.jsonl";
/// The queries a warehouse ran for a proof, one [`WarehouseRun`](crate::steps::models::WarehouseRun) a line, when its runner names them.
pub const RUNS_FILE: &str = "runs.jsonl";
/// In a typed step's proof directory, the operand types that sites of the step name and the proven class each falls in, one [`ClassSite`](crate::steps::models::ClassSite) a line.
pub const SITES_FILE: &str = "sites.jsonl";
/// How many hex digits of its key's SHA-256 name a type class's directory, `steps/<writer>/<step>/<class>/`.
pub const CLASS_DIR_DIGITS: usize = 16;
