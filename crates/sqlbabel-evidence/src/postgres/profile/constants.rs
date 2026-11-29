//! How PostgreSQL writes values in its text output and names its errors.

use sqlbabel_diagnostics::failures::models::ErrorKind;

/// How a recorded `NUMERIC` type starts before its precision and scale.
pub const NUMERIC_START: &str = "NUMERIC(";
/// The unconstrained `NUMERIC` type, whose values keep the scale they were computed with.
pub const NUMERIC_TYPE: &str = "NUMERIC";
/// The most digits a decimal Arrow holds.
pub const MAX_DECIMAL_DIGITS: u8 = 38;
/// The recorded types whose values compare as PostgreSQL's text output: `json` and `jsonb` as written, arrays as `{...}` lists.
pub const TEXT_TYPES: &[&str] = &[
    "TEXT", "NAME", "UUID", "BIT", "VARBIT", "REGTYPE", "INTERVAL", "JSON", "JSONB", "_TEXT",
    "_INT4",
];
/// How the text types with a length start.
pub const TEXT_TYPE_STARTS: &[&str] = &["VARCHAR", "BPCHAR", "BIT(", "VARBIT("];
/// The timestamp types, written in UTC with a `+00` offset when zoned.
pub const TIMESTAMP_TYPES: &[(&str, bool)] = &[("TIMESTAMP", false), ("TIMESTAMPTZ", true)];
/// The Arrow zone of `TIMESTAMPTZ` values, which the pinned session writes in UTC.
pub const UTC_ZONE: &str = "UTC";
/// What ends the text of a `TIMESTAMPTZ` value in the UTC session.
pub const UTC_OFFSET: &str = "+00";
/// A true BOOLEAN cell.
pub const TRUE_TEXT: &str = "t";
/// A false BOOLEAN cell.
pub const FALSE_TEXT: &str = "f";
/// What separates a decimal's fraction.
pub const DECIMAL_POINT: char = '.';
/// PostgreSQL's text for the special float values, and the values they are.
pub const SPECIAL_FLOATS: &[(&str, f64)] = &[
    ("NaN", f64::NAN),
    ("Infinity", f64::INFINITY),
    ("-Infinity", f64::NEG_INFINITY),
];
/// PostgreSQL's text for the infinite dates and timestamps, and whether each is the later one; DuckDB holds them as its type's largest and its negated largest value.
pub const INFINITE_TEXTS: &[(&str, bool)] = &[("infinity", true), ("-infinity", false)];
/// What ends the text of a date or timestamp before the year 1.
pub const BC_SUFFIX: &str = " BC";
/// The end of the day, which a PostgreSQL `time` may hold.
pub const END_OF_DAY_TEXT: &str = "24:00:00";
/// Microseconds in a day, the `time` the end of the day is.
pub const MICROS_PER_DAY: i64 = 86_400_000_000;
/// February, the last month the civil-to-days count reckons in the year before.
pub const FEBRUARY: i64 = 2;
/// The fields of a timestamp's clock, `HH:MM:SS`, and the digits each has.
pub const CLOCK_FIELDS: usize = 3;
pub const CLOCK_FIELD_DIGITS: usize = 2;
/// The most fraction digits of a second PostgreSQL writes.
pub const MICROSECOND_DIGITS: usize = 6;
/// The hours of a day, minutes of an hour and seconds of a minute.
pub const HOURS_PER_DAY: i64 = 24;
pub const MINUTES_PER_HOUR: i64 = 60;
pub const SECONDS_PER_MINUTE: i64 = 60;
/// The SQLSTATE of input text a type does not read, whose kind depends on the type.
pub const INPUT_SYNTAX_SQLSTATE: &str = "22P02";
/// What precedes the type read in an input syntax error's message.
pub const INPUT_TYPE_MARKER: &str = "invalid input syntax for type ";
/// The kind of malformed input by the type read.
pub const INPUT_TYPE_KINDS: &[(&str, ErrorKind)] = &[
    ("smallint", ErrorKind::NumberText),
    ("integer", ErrorKind::NumberText),
    ("bigint", ErrorKind::NumberText),
    ("numeric", ErrorKind::NumberText),
    ("real", ErrorKind::NumberText),
    ("double precision", ErrorKind::NumberText),
    ("boolean", ErrorKind::BooleanText),
    ("date", ErrorKind::DateText),
    ("time", ErrorKind::TimeText),
    ("timestamp", ErrorKind::TimestampText),
    ("timestamp with time zone", ErrorKind::TimestampText),
    ("time with time zone", ErrorKind::TimeText),
    ("interval", ErrorKind::InvalidArgument),
    ("json", ErrorKind::JsonParse),
    ("uuid", ErrorKind::InvalidArgument),
];
/// Input syntax errors whose message names the type without quoting the input, and their kinds.
pub const INPUT_SYNTAX_MESSAGES: &[(&str, ErrorKind)] =
    &[("invalid input syntax for type json", ErrorKind::JsonParse)];
/// The SQLSTATE of date and time input text a type does not read, named by the type like malformed input.
pub const DATETIME_SYNTAX_SQLSTATE: &str = "22007";
/// The SQLSTATE of a date or time out of range, whose kind depends on the message.
pub const DATETIME_RANGE_SQLSTATE: &str = "22008";
/// The kinds of a date or time out of range by how the message starts: a field PostgreSQL's input rejects, which it names no type for, a result beyond the type, or an argument a function rejects.
pub const DATETIME_RANGE_KINDS: &[(&str, ErrorKind)] = &[
    ("date/time field value out of range", ErrorKind::DateText),
    ("date field value out of range", ErrorKind::DateText),
    ("time field value out of range", ErrorKind::TimeText),
    ("date out of range", ErrorKind::NumericOverflow),
    ("timestamp out of range", ErrorKind::NumericOverflow),
    ("interval out of range", ErrorKind::NumericOverflow),
    ("origin out of range", ErrorKind::NumericOverflow),
    (
        "stride must be greater than zero",
        ErrorKind::InvalidArgument,
    ),
    ("timestamp cannot be NaN", ErrorKind::InvalidArgument),
];
/// The SQLSTATE of a feature PostgreSQL does not support, whose kind depends on the message.
pub const UNSUPPORTED_SQLSTATE: &str = "0A000";
/// The kinds of an unsupported feature by how the message starts: an argument value a function rejects as it runs.
pub const UNSUPPORTED_KINDS: &[(&str, ErrorKind)] = &[(
    "timestamps cannot be binned into intervals containing months or years",
    ErrorKind::InvalidArgument,
)];
/// The kinds of the SQLSTATEs a conversion may meet.
pub const SQLSTATE_KINDS: &[(&str, ErrorKind)] = &[
    ("22012", ErrorKind::DivisionByZero),
    ("22003", ErrorKind::NumericOverflow),
    ("2201E", ErrorKind::InvalidArgument),
    ("2201F", ErrorKind::InvalidArgument),
    ("2201G", ErrorKind::InvalidArgument),
    ("22023", ErrorKind::InvalidArgument),
    ("22011", ErrorKind::InvalidArgument),
    ("22014", ErrorKind::InvalidArgument),
    ("22016", ErrorKind::InvalidArgument),
    ("2202E", ErrorKind::InvalidArgument),
    ("21000", ErrorKind::InvalidArgument),
    ("22004", ErrorKind::InvalidArgument),
    ("22001", ErrorKind::StringTooLong),
];
