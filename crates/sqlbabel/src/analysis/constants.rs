//! Pipeline constants.

/// Keep variable names within the identifier length supported by this conversion.
pub(crate) const MAX_VARIABLE_LENGTH: usize = 255;
/// A closed stage script claims a fresh schema before it touches any user table.
pub(crate) const STAGE_SCHEMA: &str = "_sqlbabel";
pub(crate) const CATALOGUE_ATTRIBUTES: &str = "catalogue_attributes";
pub(crate) const BACKUP_UUID_LENGTH: usize = 36;
pub(crate) const PUBLIC_SCHEMA: &str = "PUBLIC";

/// The supported CSV shape has two Snowflake INT fields.
pub(crate) const STAGE_FIELDS: usize = 2;
pub(crate) const INTEGER_DIGITS: usize = 38;

/// Snowflake's identifier limit, in bytes for the unquoted ASCII subset.
pub(crate) const MAX_STAGE_NAME: usize = 255;

/// The normalized object kind of a view in a local script.
pub(crate) const VIEW: &str = "VIEW";
pub(crate) const MACRO_KIND: &str = "MACRO";
pub(crate) const TYPE_KIND: &str = "TYPE";
pub(crate) const MAX_STAGE_PARTS: usize = 3;
pub(crate) const ARGUMENT_SEPARATOR: &str = ",";
pub(crate) const SQL_NULL: &str = "NULL";
pub(crate) const NUMBER_SIGNATURE: &str = "NUMBER";
pub(crate) const TEXT_SIGNATURE: &str = "VARCHAR";
pub(crate) const SNOWFLAKE_FUNCTIONS: &str = include_str!("snowflake_functions.txt");
pub(crate) const MAX_SCRIPT_DIGITS: usize = 9;
pub(crate) const MAX_SCRIPT_COMMENT: usize = 256;
pub(crate) const MASKED_READ_STEPS: usize = 4;

/// The key recorded for a refusal that names no construct.
pub const STATEMENT_REFUSAL: &str = "statement";

/// The key for a SELECT whose CTE returns inserted rows.
pub(crate) const INSERT_CTE: &str = "node:insert_returning_cte";

/// Settings every DuckDB session running converted SQL must have: the proofs hold only in UTC.
pub const REQUIRED_DUCKDB_SETTINGS: &[(&str, &str)] = &[("TimeZone", "UTC")];

/// How a Python function's scalar values cross: VARCHAR, NUMBER, FLOAT and BOOLEAN as recorded.
pub const SCALAR_ABI: &str = "scalar-v1";
/// How a Python function's VARIANT result crosses: JSON text written by SQLBabel's runtime.
pub const VARIANT_ABI: &str = "variant-json-v1";
/// The DuckDB type a `variant-json-v1` function returns its JSON text as.
pub const VARIANT_TEXT_TYPE: &str = "VARCHAR";
/// Why a case with setup statements refuses: DuckDB does not replay case setup yet.
pub const CASE_SETUP_UNREPLAYED: &str = "case setup statements are not replayed on DuckDB yet";
/// Why a Databricks case with project functions or overrides refuses: no Databricks rule reads them.
pub const DATABRICKS_CASE_EXTRAS: &str =
    "no Databricks rule reads a case's project functions or overrides";
/// Why a PostgreSQL case with project functions or overrides is refused.
pub const POSTGRES_CASE_EXTRAS: &str =
    "no PostgreSQL rule reads a case's project functions or overrides";
/// Why a SQLite case with project functions or overrides is refused.
pub const SQLITE_CASE_EXTRAS: &str = "no SQLite rule reads a case's project functions or overrides";
/// Why a BigQuery case with project functions or overrides is refused.
pub const BIGQUERY_CASE_EXTRAS: &str =
    "no BigQuery rule reads a case's project functions or overrides";
/// Why a DuckDB case with project functions or overrides refuses: no DuckDB rule reads them.
pub const DUCKDB_CASE_EXTRAS: &str = "no DuckDB rule reads a case's project functions or overrides";
/// Why a ClickHouse case with project functions or overrides is refused.
pub const CLICKHOUSE_CASE_EXTRAS: &str =
    "no ClickHouse rule reads a case's project functions or overrides";
/// Why a case calling Python functions refuses when no interpreter is given.
pub const PYTHON_RUNTIME_MISSING: &str =
    "a Python function, which needs a Python runtime to register it: verify with --python";

/// The header a user override's file starts with.
pub const OVERRIDE_HEADER: &str = "FUNCTION";
/// The override header property listing parameters.
pub const OVERRIDE_ARGUMENTS: &str = "arguments";
/// The override header property naming the result type.
pub const OVERRIDE_RETURNS: &str = "returns";
/// The override header property naming the function it replaces.
pub const OVERRIDE_REPLACES: &str = "replaces";
/// The override header property naming its body's dialect.
pub const OVERRIDE_DIALECT: &str = "dialect";
/// The one dialect an override body may be written in.
pub const OVERRIDE_DUCKDB: &str = "duckdb";
/// The DuckDB type a VARIANT parameter of an override is held in.
pub const VARIANT_HOLDING_TYPE: &str = "JSON";
/// The extension of a user override's file.
pub const OVERRIDE_EXTENSION: &str = "sql";
/// Hex digits in a SHA-256.
pub const SHA256_HEX_LENGTH: usize = 64;
/// Snowflake aggregate and window functions, which a user override may not replace.
pub const AGGREGATE_OR_WINDOW_NAMES: &[&str] = &[
    "ANY_VALUE",
    "APPROXIMATE_JACCARD_INDEX",
    "APPROXIMATE_SIMILARITY",
    "APPROX_COUNT_DISTINCT",
    "APPROX_PERCENTILE",
    "APPROX_PERCENTILE_ACCUMULATE",
    "APPROX_PERCENTILE_COMBINE",
    "APPROX_TOP_K",
    "APPROX_TOP_K_ACCUMULATE",
    "APPROX_TOP_K_COMBINE",
    "ARRAY_AGG",
    "ARRAY_UNION_AGG",
    "ARRAY_UNIQUE_AGG",
    "AVG",
    "BITAND_AGG",
    "BITOR_AGG",
    "BITXOR_AGG",
    "BIT_AND",
    "BIT_OR",
    "BIT_XOR",
    "BOOLAND_AGG",
    "BOOLOR_AGG",
    "BOOLXOR_AGG",
    "BOOL_AND",
    "BOOL_OR",
    "CONDITIONAL_CHANGE_EVENT",
    "CONDITIONAL_TRUE_EVENT",
    "CORR",
    "COUNT",
    "COUNT_IF",
    "COVAR_POP",
    "COVAR_SAMP",
    "CUME_DIST",
    "DENSE_RANK",
    "FIRST_VALUE",
    "GROUPING",
    "GROUPING_ID",
    "HASH_AGG",
    "HLL",
    "HLL_ACCUMULATE",
    "HLL_COMBINE",
    "KURTOSIS",
    "LAG",
    "LAST_VALUE",
    "LEAD",
    "LISTAGG",
    "MAX",
    "MAX_BY",
    "MEDIAN",
    "MIN",
    "MINHASH",
    "MINHASH_COMBINE",
    "MIN_BY",
    "MODE",
    "NTH_VALUE",
    "NTILE",
    "OBJECT_AGG",
    "PERCENTILE_CONT",
    "PERCENTILE_DISC",
    "PERCENT_RANK",
    "RANK",
    "RATIO_TO_REPORT",
    "REGR_AVGX",
    "REGR_AVGY",
    "REGR_COUNT",
    "REGR_INTERCEPT",
    "REGR_R2",
    "REGR_SLOPE",
    "REGR_SXX",
    "REGR_SXY",
    "REGR_SYY",
    "ROW_NUMBER",
    "SKEW",
    "STDDEV",
    "STDDEV_POP",
    "STDDEV_SAMP",
    "SUM",
    "VARIANCE",
    "VARIANCE_POP",
    "VARIANCE_SAMP",
    "VAR_POP",
    "VAR_SAMP",
];

/// The prepared statement a SQLite case binding parameters replays.
pub const BOUND_STATEMENT: &str = "bound";

/// How the execution of a bound case's prepared statement starts.
pub const BOUND_EXECUTE: &str = "EXECUTE bound(";

pub(crate) const IDENTIFIER_LIMIT: usize = 255;
pub(crate) const TERMINATOR: &str = ";";
/// Bound the catalogue and SQL expansion from nested clones and swaps.
pub(crate) const NAMESPACE_STATEMENT_LIMIT: usize = 64;
