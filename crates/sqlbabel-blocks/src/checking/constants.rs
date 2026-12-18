//! The holding types of the check's tables, and the text it recognises.

/// The DuckDB type semi-structured Snowflake values are held in: JSON, as DuckDB has no VARIANT.
pub const SEMI_STRUCTURED_HOLDING_TYPE: &str = "JSON";

/// The keyword opening a DuckDB lambda in emitted SQL.
pub const LAMBDA_KEYWORD: &str = "lambda ";
/// How DuckDB's message for SQL it cannot parse starts.
pub const PARSER_ERROR: &str = "Parser Error";
/// How the statement defining a function stub starts.
pub const MACRO_PREFIX: &str = "CREATE OR REPLACE MACRO";

/// Turns off DuckDB's optimiser: the check parses and binds, and optimising long SQL is slow.
pub const DISABLE_OPTIMIZER: &str = "PRAGMA disable_optimizer";
/// H3 must already be installed for this DuckDB version and platform.
pub const LOAD_H3: &str = "SET autoinstall_known_extensions = false; LOAD h3";
/// Why a build without the engine refuses a requested bind: nothing in it can bind the SQL.
pub const ENGINE_ABSENT: &str = "this build has no DuckDB engine, so nothing can bind the SQL";
