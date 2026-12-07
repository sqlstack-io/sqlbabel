//! How the BigQuery recording tool writes its journals.

/// The client every BigQuery journal was recorded through.
pub const BIGQUERY_CONNECTOR: &str =
    "BigQuery jobs.query REST API, JSON cells, no dataset, maximumBytesBilled 0";
/// What names the importer in the results it writes.
pub const IMPORTER: &str = "sqlbabel import-bigquery";
/// The journal state of a statement that returned rows.
pub const SUCCEEDED: &str = "SUCCEEDED";
/// The journal state of a statement that raised an error.
pub const FAILED: &str = "FAILED";
/// The reason the recorder gives an error its dry run raised, which compiles nothing; any other error ran.
pub const DRY_RUN_REASON: &str = "dryRun";
/// The jobs API reasons that answer the statement's SQL; any other, such as a quota, a permission or a backend fault, answers the environment and records no outcome.
pub const RECORDABLE_REASONS: &[&str] = &["invalidQuery", DRY_RUN_REASON];
