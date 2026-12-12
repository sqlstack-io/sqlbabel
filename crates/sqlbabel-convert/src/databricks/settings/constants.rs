//! Session setting constants.

use crate::databricks::conversion::models::{InertValue, SearchPath};

/// The settings that change only how the warehouse splits files, reuses cached results or labels queries, never a statement's result, so their SET and RESET change nothing on DuckDB: each with whether its value is a boolean.
pub(crate) const INERT_SETTINGS: &[(&str, InertValue)] = &[
    ("MAX_FILE_PARTITION_BYTES", InertValue::ByteSize),
    ("USE_CACHED_RESULT", InertValue::Boolean),
    ("QUERY_TAGS", InertValue::Tag),
    ("STATEMENT_TIMEOUT", InertValue::Seconds),
];
/// The longest statement timeout Databricks accepts, in seconds.
pub(crate) const STATEMENT_TIMEOUT_MAX: u64 = 172_800;
/// The settings whose SET changes how Databricks evaluates later statements, each with the value a Databricks SQL session starts with where a SET to it restores the default, as a RESET does: under any other value no rule converts a later statement. LEGACY_TIME_PARSER_POLICY starts as CORRECTED, but a statement after it is refused all the same until rules read the time patterns it governs.
pub(crate) const EVALUATION_SETTINGS: &[(&str, Option<&str>)] = &[
    ("ANSI_MODE", Some("true")),
    ("LEGACY_TIME_PARSER_POLICY", None),
];
/// The setting whose SET to FALSE makes Databricks give NULL where ANSI mode raises.
pub(crate) const ANSI_SETTING: &str = "ANSI_MODE";
/// The value of ANSI_SETTING under which the rule for statements without ANSI mode applies; any other value but the start value is refused.
pub(crate) const ANSI_OFF: &str = "false";
/// The setting `SET PATH` sets.
pub(crate) const PATH_SETTING: &str = "PATH";
/// The search paths `SET PATH` may set, by the words naming them: the default path, and the system path of the built-in functions with or without the current schema after it.
pub(crate) const SEARCH_PATHS: &[(&[&str], SearchPath)] = &[
    (&["DEFAULT_PATH"], SearchPath::Default),
    (&["SYSTEM_PATH"], SearchPath::System),
    (
        &["SYSTEM_PATH", "CURRENT_SCHEMA"],
        SearchPath::SystemThenSchema,
    ),
];
/// The statements a session under a search path other than the default may run, by the parser's node: an INSERT, and the session statements.
pub(crate) const SEARCH_PATH_STATEMENTS: &[&str] = &["insert", "set_statement", "reset_statement"];
/// The value `SET QUERY_TAGS['key'] = UNSET` gives to remove a tag.
pub(crate) const UNSET_TAG: &str = "UNSET";
/// The name a SET item has in `SET -v`, which lists every setting with its meaning.
pub(crate) const VERBOSE_SETTING: &str = "-v";
/// The settings `RESET` names to restore the session's time zone.
pub(crate) const TIME_ZONE_RESETS: &[&str] = &["TIMEZONE", "TIME ZONE"];
/// The units a byte size may end with, compared without case.
pub(crate) const BYTE_SIZE_UNITS: &[&str] = &["", "b", "k", "kb", "m", "mb", "g", "gb", "t", "tb"];
