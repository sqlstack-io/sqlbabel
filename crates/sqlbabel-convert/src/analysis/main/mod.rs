pub(crate) mod conversion_depth;
pub mod placed;
#[cfg(any(
    feature = "bigquery",
    feature = "databricks",
    feature = "duckdb",
    feature = "postgres",
    feature = "sqlite"
))]
pub(crate) mod plain_assignments;
pub mod whole_statement;
pub mod written_calls;
