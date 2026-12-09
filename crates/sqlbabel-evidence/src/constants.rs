//! Evidence layout and formats.

/// Authored case files, relative to the repository root.
pub const CASES_DIR: &str = "cases";

/// Recorded results: append-only, one `<hash>.json` and usually one `<hash>.arrow` per case.
pub const RESULTS_DIR: &str = "evidence/results";
/// The account's session defaults, beside the results directory.
pub const SESSION_DEFAULTS_NAME: &str = "session_defaults.json";
/// The session defaults file in the default layout.
pub const SESSION_DEFAULTS_FILE: &str = "evidence/session_defaults.json";

/// The IANA names of the UTC zone; an account default of either proves a session pinned to UTC.
pub const UTC_ZONE_NAMES: &[&str] = &["UTC", "Etc/UTC"];
/// The session parameter naming the source engine's zone, which a clock case's profile must set or pin to UTC.
pub const TIME_ZONE_PARAMETER: &str = "TIMEZONE";

/// Pending case files for the recorder; derived, never committed.
pub const PENDING_DIR: &str = "evidence/pending";

/// Pending audit cases; derived, never committed.
pub const AUDIT_PENDING_DIR: &str = "evidence/audit/pending";

/// Fresh audit recordings; never committed.
pub const AUDIT_RESULTS_DIR: &str = "evidence/audit/results";

/// Beside a results directory, the re-recordings of results it holds to a coarser unit than their type.
pub const MICROSECOND_RESULTS_DIR: &str = "microseconds/results";

/// The version of the case, pending and result file formats.
pub const EVIDENCE_FORMAT: u32 = 1;

/// The input column holding the row number; expression results are ordered by it.
pub const ORDINAL_COLUMN: &str = "ordinal";

/// The single result column of expression cases.
pub const VALUE_COLUMN: &str = "value";

/// Appended to an equivalence case's reference for its canonical spelling.
pub const CANONICAL_SUFFIX: &str = "~canonical";

/// The relation that holds the case input rows.
pub const INPUT_RELATION: &str = "input";

/// The extension of authored case files.
pub const CASE_FILE_EXTENSION: &str = "toml";

/// The ending of a hand-written case file beside the generated file of the same form, whose cases count toward that file's required inputs.
pub const HAND_FILE_SUFFIX: &str = ".hand.toml";

/// The extension of metadata and pending files.
pub const METADATA_EXTENSION: &str = "json";

/// The length of a case hash in hexadecimal digits.
pub const CASE_HASH_LENGTH: usize = 64;

/// The case tag declaring that Snowflake is expected to raise an error.
pub const ERROR_TAG: &str = "error";
/// Why a converter with no effect rules refuses an effect case.
pub const NO_EFFECT_RULE: &str = "missing rule: no rule converts an effect case for this warehouse";
/// The case tag of an effect case, whose statements change state and whose probes read it.
pub const EFFECT_TAG: &str = "effect";
/// The parts of the table a probe reads at most: its schema and its name.
pub const MAX_TABLE_PARTS: usize = 2;

/// Quotes a project function's body in the Snowflake statement creating it.
pub const FUNCTION_BODY_QUOTE: &str = "$$";
/// The placeholders case setup and SQL may hold: the run's database and the case's fresh schema.
pub const SETUP_PLACEHOLDERS: &[&str] = &["{{run_database}}", "{{run_schema}}"];

/// How each case setup statement may start, after its words are upper-cased and single-spaced.
pub const SETUP_STATEMENT_STARTS: &[&str] = &[
    "CREATE TABLE ",
    "CREATE OR REPLACE TABLE ",
    "CREATE VIEW ",
    "CREATE OR REPLACE VIEW ",
    "CREATE TYPE ",
    "CREATE OR REPLACE TYPE ",
    "CREATE SEMANTIC VIEW ",
    "CREATE OR REPLACE SEMANTIC VIEW ",
    "INSERT INTO ",
    "SET ",
    "UNSET ",
    "ALTER SESSION SET ",
    "ALTER SESSION UNSET ",
];
/// The Snowflake Python runtime versions a case function may declare.
pub const PYTHON_RUNTIME_VERSIONS: &[&str] = &["3.11", "3.12"];
/// Upper-case query text that makes one result row depend on other input rows.
pub const ROW_COUPLING_WORDS: &[&str] = &[
    " OVER",
    "OVER(",
    "GROUP BY",
    "WITHIN GROUP",
    "DISTINCT",
    "LIMIT",
    "QUALIFY",
    "HAVING",
    "JOIN",
    "UNION",
    "INTERSECT",
    "EXCEPT ",
    "MINUS",
    "(SELECT",
    "( SELECT",
    "FLATTEN",
    "SPLIT_TO_TABLE",
    "AGG(",
    "COUNT(",
    "COUNT_IF(",
    "SUM(",
    "AVG(",
    "MIN(",
    "MAX(",
    "MIN_BY(",
    "MAX_BY(",
    "ANY_VALUE(",
    "MEDIAN(",
    "MODE(",
    "PERCENTILE",
    "STDDEV",
    "VARIANCE",
    "VAR_POP(",
    "VAR_SAMP(",
    "CORR(",
    "COVAR",
    "APPROX",
    "HLL",
    "KURTOSIS(",
    "SKEW(",
];

/// SQLSTATE classes of a Snowflake compile error, which the recorder's pre-check stops on.
pub const COMPILE_ERROR_SQLSTATE_CLASSES: &[&str] = &["0A", "42"];

/// SQLSTATE classes of a warehouse error that belongs to its case and is recorded as its outcome.
pub const RECORDABLE_SQLSTATE_CLASSES: &[&str] = &["0A", "21", "22", "42"];
/// SQLSTATEs that depend on the recording account rather than the case, never recorded.
pub const SESSION_DEPENDENT_SQLSTATES: &[&str] = &["42501"];

/// The sidecar outcome of a recording that holds rows.
pub(crate) const ROWS_OUTCOME: &str = "rows";

/// The version of the replay cache file; a file of another version is ignored.
pub const REPLAY_CACHE_FORMAT: &str = "sqlbabel-replay-cache/1";

/// What a receipt writes for the schema an effect case ran in, in the rows its statements returned.
pub const CASE_SCHEMA: &str = "<case_schema>";
/// What a receipt writes for the catalog an effect case ran in, in the rows its statements returned.
pub const HOME_CATALOG: &str = "<home_catalog>";
/// The result columns whose cells name schemas and catalogs, compared without case: those `SHOW` and `DESCRIBE` return, a function's qualified name among them, and DuckDB's for the same reads.
pub const NAME_COLUMNS: &[&str] = &[
    "catalog",
    "catalog_name",
    "database",
    "database_description_value",
    "databasename",
    "function",
    "info_value",
    "namespace",
    "schema_name",
    "table_catalog",
    "table_schema",
];
/// The key and value columns of the rows `DESCRIBE SCHEMA`, `DESCRIBE DATABASE` and `DESCRIBE CATALOG` return, one fact a row.
pub const FACT_ROW_COLUMNS: &[(&str, &str)] = &[
    ("database_description_item", "database_description_value"),
    ("info_name", "info_value"),
];
/// The columns holding one fact a line, `Key: value`, or a statement naming the case's objects: what `DESCRIBE FUNCTION`, `SHOW TABLE EXTENDED` and `SHOW CREATE TABLE` return.
pub const FACT_TEXT_COLUMNS: &[&str] = &["function_desc", "information", "createtab_stmt"];
/// The only facts a receipt writes in place of their value, by key compared without case, each with what it writes: the owner and the principals that created or last changed an object, its storage location, and its times. Every other fact is compared as returned.
pub const LISTED_FACT_KEYS: &[(&str, &str)] = &[
    ("Owner", "<owner>"),
    ("Created By", "<owner>"),
    ("Updated By", "<owner>"),
    ("Location", "<location>"),
    ("Created Time", "<time>"),
    ("Create Time", "<time>"),
    ("Created At", "<time>"),
    ("Updated At", "<time>"),
    ("Last Access", "<time>"),
];
/// DuckDB's own catalog and schema, which a replay's returned rows name where the source engine named the case's, and what a receipt writes for each.
pub const DUCKDB_CASE_NAMES: &[(&str, &str)] = &[("memory", HOME_CATALOG), ("main", CASE_SCHEMA)];
