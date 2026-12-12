//! The clock functions and the session time zone: which names read the clock, and how a read is refused or kept.

/// CURRENT_TIMEZONE, which reads the session's time zone.
pub(crate) const CURRENT_TIMEZONE_NAME: &str = "CURRENT_TIMEZONE";
/// The zone DuckDB's session runs in, as it was set.
pub(crate) const DUCKDB_SESSION_ZONE: &str = "current_setting('TimeZone')";
/// The functions that read the session time zone though they neither take nor return a TIMESTAMP: an instant's text or count of seconds, written or parsed in that zone, and the zone's current date and wall time.
pub(crate) const SESSION_ZONE_READERS: &[&str] = &[
    "CURDATE",
    "CURRENT_DATE",
    "CURRENT_TIME",
    "FROM_UNIXTIME",
    "LOCALTIME",
    "LOCALTIMESTAMP",
    "TO_UNIX_TIMESTAMP",
    "UNIX_TIMESTAMP",
];
/// The clock functions Databricks' grammar also reads as bare keywords, without parentheses.
pub(crate) const BARE_CLOCK_NAMES: &[&str] = &[
    "CURRENT_DATE",
    "CURRENT_TIME",
    "CURRENT_TIMESTAMP",
    "LOCALTIME",
];
/// The clock functions, each read once at the statement's start.
pub(crate) const CLOCK_NAMES: &[&str] = &[
    "NOW",
    "GETDATE",
    "CURDATE",
    "CURRENT_DATE",
    "CURRENT_TIME",
    "CURRENT_TIMESTAMP",
    "LOCALTIME",
    "LOCALTIMESTAMP",
];
/// Why a clock read inside a transaction is refused: Databricks reads the clock per statement, DuckDB once per transaction.
pub(crate) const CLOCK_IN_TRANSACTION_REASON: &str = "no rule converts a clock read inside a transaction, which Databricks reads per statement and DuckDB once per transaction";
/// Why a column default reading the clock is refused: an insert inside a transaction would read DuckDB's transaction start.
pub(crate) const CLOCK_DEFAULT_REASON: &str = "no rule converts a column default that reads the clock, which Databricks reads per inserting statement and DuckDB once per transaction";
/// The one precision a timestamp clock keeps as DuckDB reads it: microseconds, Databricks' default.
pub(crate) const CLOCK_PRECISION: &str = "6";
