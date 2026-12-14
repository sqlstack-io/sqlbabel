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
/// The seconds precision of a microsecond clock read; Databricks rejects any lower precision of a TIMESTAMP clock.
pub(crate) const MICROSECOND_DIGITS: u32 = 6;
/// Why a TIMESTAMP clock read below microseconds is rejected, as Databricks rejects it.
pub(crate) const CLOCK_PRECISION_ERROR: &str = "Databricks rejects a TIMESTAMP clock read at a seconds precision below 6: it takes 6, or 7 to 9 for nanoseconds";
/// The spellings of the time zone setting in `SET`.
pub(crate) const TIME_ZONE_NAMES: &[&str] = &["TIME ZONE", "TIMEZONE"];
/// ICU's placeholder for a zone it does not know: DuckDB sets it without an error and reads times in UTC there.
pub(crate) const UNKNOWN_ICU_ZONE: &str = "Etc/Unknown";
/// The zone both engines name alike besides `Area/Place` names.
pub(crate) const UTC_ZONE: &str = "UTC";
/// Why a statement reading or writing times is refused once the script sets a zone other than UTC, before the zone.
pub(crate) const SCRIPT_ZONE_REASON: &str = "session_zone: no rule converts a statement reading or writing times after the script sets the session time zone to";
/// The functions a statement may call under a session zone other than UTC: those recorded reading times in that zone as DuckDB, set to it, reads them.
pub(crate) const ZONE_RECORDED_READS: &[&str] = &["FROM_UNIXTIME", "HOUR", "TO_DATE"];
/// The calls of ZONE_RECORDED_READS recorded reading ZONE_RECORDED_INSTANT of a literal under a session zone.
pub(crate) const ZONE_INSTANT_READERS: &[&str] = &["HOUR", "TO_DATE"];
/// The instant ZONE_INSTANT_READERS are recorded reading under a session zone.
pub(crate) const ZONE_RECORDED_INSTANT: &str = "TIMESTAMP_SECONDS";
/// The literal kinds TIMESTAMP, on both sides of `=`, and ZONE_RECORDED_INSTANT are recorded reading under any session zone: epoch seconds, an instant.
pub(crate) const ZONE_RECORDED_TIMESTAMP_ARGUMENTS: &[&str] = &["number"];
/// The literal kind TIMESTAMP reads as the start of its day in the session zone, recorded only under ZONE_RECORDED_MIDNIGHTS.
pub(crate) const ZONE_MIDNIGHT_ARGUMENT: &str = "date";
/// The session zones recorded reading a DATE's start of day as DuckDB does: zones whose local midnight is never repeated. Where a transition repeats midnight, DuckDB takes the later offset and Java's start of day probably the earlier one.
pub(crate) const ZONE_RECORDED_MIDNIGHTS: &[&str] = &["Asia/Kolkata"];
/// Why, after the zone: the conversions of times hold for a UTC session only, beyond ZONE_RECORDED_READS.
pub(crate) const SCRIPT_ZONE_DETAIL: &str =
    "where Databricks reads and writes times in that zone and the converted SQL reads them in UTC";
/// Nanoseconds per second, which Databricks counts a DOUBLE of seconds in before truncating.
pub(crate) const NANOS_PER_SECOND: i64 = 1_000_000_000;
/// Nanoseconds per microsecond.
pub(crate) const NANOS_PER_MICRO: i64 = 1_000;
/// The constructor whose count survives a direct read without a microsecond cast.
pub(crate) const TIMESTAMP_NANOS_NAME: &str = "TIMESTAMP_NANOS";
/// Width of a nanosecond fraction before trimming trailing zeros.
pub(crate) const NANOS_DIGITS: u8 = 9;
/// Precision of the scale-zero DECIMAL returned by UNIX_NANOS.
pub(crate) const UNIX_NANOS_PRECISION: u8 = 21;
/// Why `UNIX_NANOS` is a rejection: Databricks takes only a TIMESTAMP of 7 to 9 fraction digits, and every timestamp here holds microseconds.
pub(crate) const NANOS_TIMESTAMP_ERROR: &str = "UNIX_NANOS takes a TIMESTAMP of 7 to 9 fraction digits, so Databricks rejects a microsecond TIMESTAMP or TIMESTAMP_NTZ and text";
/// Microseconds per second.
pub(crate) const MICROS_PER_SECOND: i64 = 1_000_000;
/// Microseconds per millisecond.
pub(crate) const MICROS_PER_MILLI: i64 = 1_000;
