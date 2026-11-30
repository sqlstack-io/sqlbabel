//! Command-line text shared by every command.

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
pub const DATABRICKS_OPTIONS_ERROR: &str = "--dialect databricks takes no project, schema, session, override, verified-override, python-runtime or allow option";
/// The session profile a PostgreSQL conversion runs under: UTC and C collation, as the recorded results.
pub const POSTGRES_PROFILE: &str = "pg-default-v1";
/// The session profile `--dialect sqlite` reports.
pub const SQLITE_PROFILE: &str = "sqlite-default-v1";
/// Why `--dialect sqlite` exits 2 with a Snowflake-only option.
pub const SQLITE_OPTIONS_ERROR: &str = "--dialect sqlite takes no project, schema, session, override, verified-override, python-runtime or allow option";
/// Why `--bind` exits 2 with a dialect other than SQLite.
pub const BIND_DIALECT_ERROR: &str = "--bind takes --dialect sqlite";
/// Why `--dialect postgres` exits 2 with a Snowflake-only option.
pub const POSTGRES_OPTIONS_ERROR: &str = "--dialect postgres takes no project, schema, session, override, verified-override, python-runtime or allow option";
