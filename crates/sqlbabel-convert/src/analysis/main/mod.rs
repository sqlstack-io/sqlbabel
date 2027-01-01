#[cfg(any(feature = "duckdb", feature = "postgres"))]
pub(crate) mod beside_a_divide;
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
