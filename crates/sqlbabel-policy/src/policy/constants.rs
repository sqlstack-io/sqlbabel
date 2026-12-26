//! Policy file identity.

/// Statistics are specific to the optimizer that consumes them.
pub const OPTIMIZER_STATISTICS: &str = "optimizer_statistics";

/// A direct DuckDB integer result with the same value in a signed Databricks type.
pub const SIGNED_INTEGER_RESULT: &str = "signed_integer_result";

/// A direct DuckDB interval represented by one ANSI interval family.
pub const INTERVAL_RESULT: &str = "interval_result";

/// Independent calendar and clock fields of a direct interval result.
pub const INTERVAL_FIELDS: &str = "interval_fields";

/// The full unsigned digest as decimal text.
pub const DIGEST_DIGITS: &str = "digest_digits";

/// Seconds and milliseconds returned in a microsecond timestamp.
pub const CLOCK_PRECISION: &str = "clock_precision";

/// Sub-microsecond digits dropped from a direct clock result.
pub const NANOSECOND_TRUNCATION: &str = "nanosecond_truncation";

/// A Databricks aggregate can read its group's rows in a different order.
pub const UNORDERED_PICK: &str = "unordered_pick";
/// A typed NUMBER step lowered in a type class no step proof covers.
pub const UNPROVEN_STEP_CLASS: &str = "unproven_step_class";

/// Direct estimates computed with different aggregate algorithms.
pub const APPROXIMATE_RESULT: &str = "approximate_result";

/// The evidence policy, compiled in as the built-in defaults.
pub const EVIDENCE_TEXT: &str = include_str!("../../policy.toml");

/// The evidence policy file within this crate, as the repository's evidence commands read it.
pub const EVIDENCE_FILE: &str = "crates/sqlbabel-policy/policy.toml";

/// The time zone every session profile runs in, Snowflake's `TIMEZONE` and DuckDB's `TimeZone`.
pub const SESSION_TIME_ZONE: &str = "UTC";
/// UTC as a Databricks session reports it by default, which DuckDB's `TimeZone` reports as set.
pub const ETC_UTC_ZONE: &str = "Etc/UTC";
/// The spellings of UTC a profile's DuckDB session may use: the zone is the same, only what reading it returns differs.
pub const UTC_ZONE_SPELLINGS: [&str; 2] = [SESSION_TIME_ZONE, ETC_UTC_ZONE];

/// The Snowflake session parameter naming the session time zone.
pub const TIMEZONE_PARAMETER: &str = "TIMEZONE";

/// The Snowflake session parameter making quoted identifiers resolve to upper case too.
pub const QUOTED_IDENTIFIERS_IGNORE_CASE: &str = "QUOTED_IDENTIFIERS_IGNORE_CASE";

/// The session's current database, which completes a relation name written without one.
pub const DATABASE_PARAMETER: &str = "DATABASE";

/// The session's current schema, which completes a relation name written without one.
pub const SCHEMA_PARAMETER: &str = "SCHEMA";

/// Session parameters that cannot change a result, accepted and ignored, each with why.
pub const RESULT_NEUTRAL_SESSION_PARAMETERS: &[(&str, &str)] = &[
    ("QUERY_TAG", "a label recorded in query history"),
    (
        "USE_CACHED_RESULT",
        "the result cache returns only a result identical to recomputing it",
    ),
    (
        "STATEMENT_TIMEOUT_IN_SECONDS",
        "a timeout can only cancel a statement, never change its rows",
    ),
    (
        "STATEMENT_QUEUED_TIMEOUT_IN_SECONDS",
        "a queueing timeout can only cancel a statement, never change its rows",
    ),
    (
        "ABORT_DETACHED_QUERY",
        "whether a statement is cancelled when its client disconnects",
    ),
    (
        "CLIENT_SESSION_KEEP_ALIVE",
        "a client heartbeat keeping the session open",
    ),
];

/// The profile holding Snowflake's documented defaults, which a parameter left unset takes.
pub const DEFAULT_SESSION_PROFILE: &str = "utc-v1";

/// The only schema version this build understands.
pub const SCHEMA_VERSION: u32 = 2;

/// The fields every `[divergences.<id>]` entry must give.
pub const DIVERGENCE_FIELDS: [&str; 5] = ["constructs", "replay", "default", "reason", "failure"];

/// The most units in the last place a divergence may let a 64-bit float differ by: the last 4 bits, for results whose engine leaves its rounding unstated, such as an aggregate's running sums.
pub const MAX_DIVERGENCE_FLOAT64_ULPS: u32 = 16;

/// The most character edits between a misspelt divergence id and the one it suggests.
pub const MAX_SPELLING_DISTANCE: usize = 2;

/// Cube roots can round differently across DuckDB builds.
pub const CBRT_ROUNDING: &str = "cbrt_rounding";
/// HASH values differ from Snowflake's; equal inputs hash equally within one run.
pub const HASH_DIVERGENCE: &str = "hash";
/// The divergence where DuckDB raises for a nanosecond timestamp outside its range.
pub const TIMESTAMP_RANGE: &str = "timestamp_range";
/// PERCENTILE_CONT raises where it would interpolate between two different values.
pub const PERCENTILE_INTERPOLATION: &str = "percentile_interpolation";
/// TRY_ conversions of text to DATE raise for spellings no recording shows.
pub const DATE_TEXT_SPELLING: &str = "date_text_spelling";
/// The divergence of the current date and time, which differ between engines and runs.
pub const CURRENT_TIME: &str = "current_time";
/// The divergence of a timestamp's text where truncating and rounding to milliseconds differ.
pub const TIMESTAMP_TEXT_ROUNDING: &str = "timestamp_text_rounding";
/// The divergence of a function whose source result is an estimate within a documented bound, converted to the exact value.
pub const ESTIMATE: &str = "estimate";
/// The divergence of APPROX_TOP_K over rows where its sketch may return fewer than k items, which the converted SQL raises on.
pub const TOP_K_CUTOFF: &str = "top_k_cutoff";
/// Approximate distinct counts use DuckDB's estimator instead of Snowflake's.
pub const HLL_ESTIMATE: &str = "hll_estimate";
/// The divergence of ANY_VALUE, whose choice among a group's values differs between engines.
pub const ANY_VALUE_CHOICE: &str = "any_value_choice";
/// ANY_VALUE of a FLOAT group holding a zero, where Snowflake may return a zero whose sign no row holds: raised.
pub const ANY_VALUE_FLOAT_ZERO: &str = "any_value_float_zero";
/// The assumption that DuckDB's `TimeZone` is the Databricks session's time zone, spelled alike.
pub const DATABRICKS_SESSION_ZONE: &str = "databricks_session_zone";
/// The divergence of MODE, whose choice among values tied for most frequent differs between engines.
pub const MODE_TIES: &str = "mode_ties";
/// The divergence where DuckDB raises for a zoned timestamp with a sub-microsecond part.
pub const TIMESTAMP_TZ_SUBMICRO: &str = "timestamp_tz_submicro";
/// MODE over no rows without GROUP BY, which Snowflake answers by plan: raised.
pub const MODE_OF_NO_ROWS: &str = "mode_of_no_rows";
/// The assumption that a TIMESTAMP_TZ source column holds the offset its schema declares.
pub const DECLARED_OFFSET: &str = "declared_offset";
/// The assumption that the session time zone is UTC, in Snowflake and DuckDB alike.
pub const SESSION_TIMEZONE_UTC: &str = "session_timezone_utc";
/// The divergence where DuckDB raises an error for a value beyond its numeric range.
pub const NUMERIC_RANGE: &str = "numeric_range";
/// The divergence for ARRAY_AGG without WITHIN GROUP of several distinct values.
pub const ARRAY_AGG_ORDER: &str = "array_agg_order";
/// The divergence for LISTAGG of different values tied on every WITHIN GROUP key.
pub const LISTAGG_ORDER: &str = "listagg_order";
/// The assumption a Python project function call relies on: its handler runs locally as in Snowflake.
pub const PROJECT_UDF: &str = "project_udf";
/// Known differences the policy no longer lists; naming one in `[allow]` is an error that says to delete it.
pub const REMOVED_DIFFERENCES: [&str; 3] = ["random", "sequences", "uuid"];
/// The divergence of a Python value whose crossing no recording shows, which SQLBabel's runtime raises.
pub const PYTHON_VALUE_CROSSING: &str = "python_value_crossing";
/// The assumption a user override relies on: its DuckDB SQL gives what the function it replaces gives.
pub const USER_OVERRIDE: &str = "user_override";
/// A zone name per row whose spelling no recording shows Snowflake accepting, raised.
pub const TIME_ZONE_SPELLING: &str = "time_zone_spelling";
/// A region name read by the rules of DuckDB's tz database release, which can differ from the source engine's.
pub const ZONE_RULES: &str = "zone_rules";
/// The divergence of zoned text whose offset is not +00:00, raised where its wall time matters.
pub const TIMESTAMP_TZ_OFFSET: &str = "timestamp_tz_offset";
