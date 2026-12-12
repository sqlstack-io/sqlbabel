//! How the BigQuery recording tool writes its journals.

/// The client every BigQuery journal was recorded through.
pub const BIGQUERY_CONNECTOR: &str = "BigQuery jobs.insert query jobs, query cache off, JSON cells, no dataset, maximumBytesBilled 0";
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
/// The client every BigQuery effect receipt was recorded through.
pub const BIGQUERY_EFFECT_CONNECTOR: &str = "BigQuery jobs.insert query jobs, query cache off, JSON cells, a scratch default dataset, maximumBytesBilled 10485760 for each table a statement or probe may read";
/// The most bytes one effect statement may bill for each table it reads: BigQuery's 10 MB minimum for each table a statement touches.
pub const EFFECT_STATEMENT_BYTES: u64 = 10_485_760;
/// The tables one probe may bill for: the table or view it reads and the `INFORMATION_SCHEMA` view it reads that relation's columns or comments from.
pub const EFFECT_PROBE_TABLES: u64 = 2;
