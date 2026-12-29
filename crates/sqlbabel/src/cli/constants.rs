//! Command-line text shared by every command.

use sqlbabel_convert::duckdb::conversion::constants::SESSION_ZONE_DIVERGENCE;
use sqlbabel_convert::postgres::conversion::constants::SESSION_ZONE_DIVERGENCE as POSTGRES_SESSION_ZONE;
use sqlbabel_diagnostics::classification::models::ConstructFamily;
use sqlbabel_policy::policy::constants::{
    DATABRICKS_SESSION_ZONE, TIMEZONE_PARAMETER, UTC_ZONE_SPELLINGS,
};

use sqlbabel_policy::bigquery::main::bigquery_policy::bigquery_policy;
use sqlbabel_policy::clickhouse::main::clickhouse_policy::clickhouse_policy;
use sqlbabel_policy::databricks::main::databricks_policy::databricks_policy;
use sqlbabel_policy::databricks::main::known_difference::known_difference as databricks_difference;
use sqlbabel_policy::duckdb::constants::{DATABRICKS_DIFFERENCES, DECLARED_CALENDAR};
use sqlbabel_policy::duckdb::main::duckdb_clickhouse_policy::duckdb_clickhouse_policy;
use sqlbabel_policy::duckdb::main::duckdb_databricks_policy::duckdb_databricks_policy;
use sqlbabel_policy::duckdb::main::duckdb_policy::duckdb_policy;
use sqlbabel_policy::duckdb::main::duckdb_snowflake_policy::duckdb_snowflake_policy;
use sqlbabel_policy::duckdb::main::known_difference::known_difference as duckdb_difference;
use sqlbabel_policy::postgres::main::known_difference::known_difference as postgres_difference;
use sqlbabel_policy::postgres::main::postgres_policy::postgres_policy;
use sqlbabel_policy::sqlite::main::sqlite_policy::sqlite_policy;

use crate::analysis::models::RuleDialect;
use crate::cli::models::{DeclaredSetting, DialectReporting};

/// What each exit status means, shown after the top-level help.
pub const EXIT_STATUS_HELP: &str = "Exit status of check, convert, function and run:\n  \
    0  the command succeeded\n  \
    1  check found a problem, something was refused, or run's rows differ from --expect\n  \
    2  the command could not run: bad arguments, an unreadable file, or input without SQL\n\
    census exits 0 when every file converts, 1 when any is blocked, and 2 when it cannot run.\n\
    index exits 0 when it finishes, refused files included, and 2 when it cannot run.";

/// What allowance errors call the caller's `allow` when it names no place for them.
pub const ALLOW_OPTION: &str = "the allow option";
/// What allows the project's Python functions in place of an allowance.
pub const PYTHON_RUNTIME_OPTION: &str =
    "pass python_runtime when a Python runtime registers the project's functions";
/// The session profile a Databricks conversion runs under: UTC, ANSI mode, as the recorded results.
pub const DATABRICKS_PROFILE: &str = "dbx-default-v1";
/// Why `--dialect databricks` exits 2 with a Snowflake-only option.
pub const DATABRICKS_OPTIONS_ERROR: &str = "--dialect databricks takes no project, schema, override, verified-override or python-runtime option";
/// The operand family whose values a step proof holds as VARIANT text.
pub const VARIANT_FAMILY: &str = "variant";
/// The session profile a PostgreSQL conversion runs under: UTC and C collation, as the recorded results.
pub const POSTGRES_PROFILE: &str = "pg-default-v1";
/// The session profile `--dialect sqlite` reports.
pub const SQLITE_PROFILE: &str = "sqlite-default-v1";
/// Why `--dialect sqlite` exits 2 with a Snowflake-only option.
pub const SQLITE_OPTIONS_ERROR: &str = "--dialect sqlite takes no project, schema, override, verified-override or python-runtime option";
/// The session profile a BigQuery conversion runs under: UTC, as the recorded results.
pub const BIGQUERY_PROFILE: &str = "bigquery-default-v1";
/// Why `--dialect bigquery` exits 2 with a Snowflake-only option.
pub const BIGQUERY_OPTIONS_ERROR: &str = "--dialect bigquery takes no project, schema, override, verified-override or python-runtime option";
/// The session profile DuckDB → BigQuery conversions run under.
pub const DUCKDB_PROFILE: &str = "bigquery-default-v1";
/// Why `--dialect duckdb` exits 2 with a Snowflake-only option.
pub const DUCKDB_OPTIONS_ERROR: &str =
    "--dialect duckdb takes no schema, override, verified-override or python-runtime option";
/// Why `convert` exits 2 for a source and target no rules convert between.
pub const TARGET_ERROR: &str = "--dialect duckdb takes --target bigquery, --target clickhouse, --target databricks or --target snowflake";
/// Only SQLite parameters and Snowflake stages have bindings.
pub const BIND_DIALECT_ERROR: &str = "--bind takes --dialect sqlite or --dialect snowflake";
/// Why `--view` exits 2 with another source dialect.
pub const VIEW_DIALECT_ERROR: &str = "--view takes --dialect duckdb --target bigquery";
/// Why `--dialect postgres` exits 2 with a Snowflake-only option.
pub const POSTGRES_OPTIONS_ERROR: &str = "--dialect postgres takes no project, schema, override, verified-override or python-runtime option";
/// Every construct family, to read a provenance key's prefix back.
pub const CONSTRUCT_FAMILIES: [ConstructFamily; 6] = [
    ConstructFamily::Node,
    ConstructFamily::Function,
    ConstructFamily::Cast,
    ConstructFamily::Join,
    ConstructFamily::Clause,
    ConstructFamily::Syntax,
];
/// The session parameters `--dialect databricks` takes: its time zone, which confirms DuckDB's. Conversions are proven only in UTC, so only UTC's spellings are taken.
pub(crate) const DATABRICKS_SETTINGS: [DeclaredSetting; 1] = [DeclaredSetting {
    name: TIMEZONE_PARAMETER,
    valid: |zone| UTC_ZONE_SPELLINGS.contains(&zone),
    rejected: "Databricks conversions are proven only in UTC; give UTC or Etc/UTC, as the \
               Databricks session reports it",
    confirms: DATABRICKS_SESSION_ZONE,
}];
/// How `convert` reads Databricks SQL.
pub(crate) const DATABRICKS_REPORTING: DialectReporting = DialectReporting {
    dialect: "databricks",
    title: "Databricks",
    rules: None,
    profile: DATABRICKS_PROFILE,
    options_error: DATABRICKS_OPTIONS_ERROR,
    policy: databricks_policy,
    declared: &DATABRICKS_SETTINGS,
    entry: databricks_difference,
};
/// The session parameters `--dialect postgres` takes: its time zone, which confirms DuckDB's. Conversions are proven only in UTC, so only UTC's spellings are taken.
pub(crate) const POSTGRES_SETTINGS: [DeclaredSetting; 1] = [DeclaredSetting {
    name: TIMEZONE_PARAMETER,
    valid: |zone| UTC_ZONE_SPELLINGS.contains(&zone),
    rejected: "PostgreSQL conversions are proven only in UTC; give UTC or Etc/UTC, as both \
               sessions' TimeZone",
    confirms: POSTGRES_SESSION_ZONE,
}];
/// How `convert` reads PostgreSQL, whose only session parameter is the time zone.
pub(crate) const POSTGRES_REPORTING: DialectReporting = DialectReporting {
    dialect: "postgres",
    title: "PostgreSQL",
    rules: Some(RuleDialect::Postgres),
    profile: POSTGRES_PROFILE,
    options_error: POSTGRES_OPTIONS_ERROR,
    policy: postgres_policy,
    declared: &POSTGRES_SETTINGS,
    entry: postgres_difference,
};
/// Only the direct ClickHouse reader has recorded results.
pub const CLICKHOUSE_TARGET_ERROR: &str = "--dialect clickhouse takes only --target duckdb";
/// The fixed ClickHouse profile permits no session overrides or known differences.
pub(crate) const CLICKHOUSE_REPORTING: DialectReporting = DialectReporting {
    dialect: "clickhouse",
    title: "ClickHouse",
    rules: None,
    profile: "clickhouse-default-v1",
    options_error: "--dialect clickhouse takes no project, schema, override, verified-override or python-runtime option",
    policy: clickhouse_policy,
    declared: &[],
    entry: |_| None,
};
/// How `convert` reads BigQuery GoogleSQL, which declares no session parameter.
pub(crate) const BIGQUERY_REPORTING: DialectReporting = DialectReporting {
    dialect: "bigquery",
    title: "BigQuery",
    rules: None,
    profile: BIGQUERY_PROFILE,
    options_error: BIGQUERY_OPTIONS_ERROR,
    policy: bigquery_policy,
    declared: &[],
    entry: |_| None,
};
/// The session parameters `--dialect duckdb` takes: DuckDB's time zone, which conversions are proven in only as UTC.
pub(crate) const DUCKDB_SETTINGS: [DeclaredSetting; 1] = [DeclaredSetting {
    name: TIMEZONE_PARAMETER,
    valid: |zone| UTC_ZONE_SPELLINGS.contains(&zone),
    rejected: "DuckDB conversions for BigQuery are proven only in UTC; give UTC or Etc/UTC, as \
               DuckDB's TimeZone setting",
    confirms: SESSION_ZONE_DIVERGENCE,
}];
/// How `convert` reads DuckDB SQL for BigQuery, whose only session parameter is DuckDB's time zone.
pub(crate) const DUCKDB_REPORTING: DialectReporting = DialectReporting {
    dialect: "duckdb",
    title: "DuckDB",
    rules: None,
    profile: DUCKDB_PROFILE,
    options_error: DUCKDB_OPTIONS_ERROR,
    policy: duckdb_policy,
    declared: &DUCKDB_SETTINGS,
    entry: duckdb_difference,
};
/// DuckDB queries for Databricks use no BigQuery allowances.
pub(crate) const DUCKDB_DATABRICKS_REPORTING: DialectReporting = DialectReporting {
    profile: "dbx-default-v1",
    policy: duckdb_databricks_policy,
    declared: &[],
    entry: |name| {
        DATABRICKS_DIFFERENCES
            .iter()
            .find(|entry| entry.name == name)
    },
    ..DUCKDB_REPORTING
};
/// ClickHouse output uses its UTC writer profile without BigQuery opt-ins.
pub(crate) const DUCKDB_CLICKHOUSE_REPORTING: DialectReporting = DialectReporting {
    profile: "clickhouse-utc-v1",
    policy: duckdb_clickhouse_policy,
    declared: &[],
    entry: |_| None,
    ..DUCKDB_REPORTING
};
/// Snowflake output has its own recording policy and no inherited opt-ins.
pub(crate) const DUCKDB_SNOWFLAKE_REPORTING: DialectReporting = DialectReporting {
    profile: "snowflake-default-v1",
    policy: duckdb_snowflake_policy,
    declared: &[],
    entry: |name| (name == DECLARED_CALENDAR.name).then_some(&DECLARED_CALENDAR),
    ..DUCKDB_REPORTING
};
/// How `convert` reads SQLite, which declares no session parameter.
pub(crate) const SQLITE_REPORTING: DialectReporting = DialectReporting {
    dialect: "sqlite",
    title: "SQLite",
    rules: Some(RuleDialect::Sqlite),
    profile: SQLITE_PROFILE,
    options_error: SQLITE_OPTIONS_ERROR,
    policy: sqlite_policy,
    declared: &[],
    entry: |_| None,
};

/// What `sqlbabel step-proof prove` records for `sqlbabel step-proof seal`: the run so far.
pub(crate) const STEP_RUN_FILE: &str = "run.json";
/// The query `sqlbabel step-proof prove` writes to run the writer's lowering on the warehouse.
pub(crate) const STEP_WRITER_QUERY_FILE: &str = "writer.run.sql";
