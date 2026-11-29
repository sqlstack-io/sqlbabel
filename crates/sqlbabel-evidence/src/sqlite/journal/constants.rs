//! How the SQLite recording tool writes its journals.

/// How every SQLite journal was recorded.
pub const SQLITE_CONNECTOR: &str =
    "SQLite C API in-process: sqlite3_prepare_v2, sqlite3_step and sqlite3_column_type";
/// What names the importer in the results it writes.
pub const IMPORTER: &str = "sqlbabel import-sqlite";
/// The journal state of a statement that returned rows.
pub const SUCCEEDED: &str = "SUCCEEDED";
/// The journal state of a statement that raised an error.
pub const FAILED: &str = "FAILED";
/// The phase of an error raised while the statement ran, the only errors that are case outcomes; one raised while preparing it is the statement's own fault.
pub const STEP_PHASE: &str = "step";
