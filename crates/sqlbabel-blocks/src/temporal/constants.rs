//! The literal date formats TRY_TO_DATE converts and the timestamp format elements read.

use crate::temporal::models::{DateFormat, TimestampField};

/// Numeric date mask with the year first and hyphen separators.
pub const YMD_MASK: &str = "YYYY-MM-DD";

/// Unmatched text a numeric format reads as NULL, as recorded: a letter but ISO `T`/`Z`, or digits.
pub const NUMERIC_DATE_NULL_PATTERN: &str = r"^[ -~]*[A-SU-Ya-su-y][ -~]*$|^[0-9.:/-]+( [0-9:]+)?$|^\+\d+$|^ *\d{1,2}\. ?\d{1,2}\. ?\d{4} *$|^\d{4}-\d{1,2}-\d{1,2} $";

/// Supported date formats, matched without regard to ASCII case.
pub const DATE_FORMATS: &[DateFormat] = &[
    DateFormat {
        snowflake: "DD-MON-YYYY",
        pattern: r"(?i)^ ?(\d{1,2})-(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)-(\d{4}) ?$",
        groups: (3, 2, 1),
        two_digit_year: false,
        named_month: true,
        null_pattern: Some(r"(?i)^\d{2}-[a-z]{3}-\d{4}[a-z]$"),
    },
    DateFormat {
        snowflake: "MON DD, YYYY",
        pattern: r"(?i)^(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec) (\d{1,2}), (\d{4})$",
        groups: (3, 1, 2),
        two_digit_year: false,
        named_month: true,
        null_pattern: Some(r"(?i)^( [a-z]{3} \d{2}, \d{4} |[a-z]{3} \d{2}, \d{4}[a-z])$"),
    },
    DateFormat {
        snowflake: "YYYY-MM-DD HH24:MI:SS",
        pattern: r"^(\d{4})-(\d{1,2})-(\d{1,2}) (?:[01]?\d|2[0-3]):[0-5]?\d:[0-5]?\d$",
        groups: (1, 2, 3),
        two_digit_year: false,
        named_month: false,
        null_pattern: Some(
            r"^( \d{4}-\d\d-\d\d \d\d:\d\d:\d\d |\d{4}-\d\d-\d\d \d\d:\d\d:\d\d[a-zA-Z])$",
        ),
    },
    DateFormat {
        snowflake: "YYYYMMDD",
        pattern: "^([0-9]{4})([0-9]{2})([0-9]{2})$",
        groups: (1, 2, 3),
        two_digit_year: false,
        named_month: false,
        null_pattern: Some(r"^ \d{8} $|^\d{8}[a-zA-Z]$"),
    },
    DateFormat {
        snowflake: YMD_MASK,
        pattern: r"^(\d{1,4})-(\d{1,2})-(\d{1,2}) *$",
        groups: (1, 2, 3),
        two_digit_year: false,
        named_month: false,
        null_pattern: Some(NUMERIC_DATE_NULL_PATTERN),
    },
    DateFormat {
        snowflake: "DD.MM.YYYY",
        pattern: r"^ *([0-9]{1,2})\.([0-9]{1,2})\.([0-9]{1,4}) *$",
        groups: (3, 2, 1),
        two_digit_year: false,
        named_month: false,
        null_pattern: Some(NUMERIC_DATE_NULL_PATTERN),
    },
    DateFormat {
        snowflake: "DD.MM.YY",
        pattern: r"^([0-9]{2})\.([0-9]{2})\.([0-9]{2})$",
        groups: (3, 2, 1),
        two_digit_year: true,
        named_month: false,
        null_pattern: Some(r"^\d\d\.\d\d\.\d\d[a-zA-Z]$"),
    },
    DateFormat {
        snowflake: "YY-MM-DD",
        pattern: "^([0-9]{1,2})-([0-9]{1,2})-([0-9]{1,2})$",
        groups: (1, 2, 3),
        two_digit_year: true,
        named_month: false,
        null_pattern: Some(NUMERIC_DATE_NULL_PATTERN),
    },
    DateFormat {
        snowflake: "DD-MM-YY",
        pattern: "^([0-9]{2})-([0-9]{2})-([0-9]{2})$",
        groups: (3, 2, 1),
        two_digit_year: true,
        named_month: false,
        null_pattern: Some(r"^\d\d-\d\d-\d\d[a-zA-Z]$"),
    },
    DateFormat {
        snowflake: "DD/MM/YYYY",
        pattern: "^([0-9]{1,2})/([0-9]{1,2})/([0-9]{4})$",
        groups: (3, 2, 1),
        two_digit_year: false,
        named_month: false,
        null_pattern: Some(r"^\d\d/\d\d/\d{4}[a-zA-Z]$"),
    },
    DateFormat {
        snowflake: "DD-MM-YYYY",
        pattern: "^ *([0-9]{1,2})-([0-9]{1,2})-([0-9]{1,4})$",
        groups: (3, 2, 1),
        two_digit_year: false,
        named_month: false,
        null_pattern: Some(NUMERIC_DATE_NULL_PATTERN),
    },
    DateFormat {
        snowflake: "DD. MM. YYYY",
        pattern: r"^([0-9]{1,2})\. ?([0-9]{1,2})\. ?([0-9]{4})$",
        groups: (3, 2, 1),
        two_digit_year: false,
        named_month: false,
        null_pattern: Some(r"^\d\d\. \d\d \d{4}$"),
    },
    DateFormat {
        snowflake: "YYYY.MM.DD",
        pattern: r"^([0-9]{4})\.([0-9]{1,2})\.([0-9]{1,2})$",
        groups: (1, 2, 3),
        two_digit_year: false,
        named_month: false,
        null_pattern: Some(r"^\d{4}-\d\d-\d\d$"),
    },
    DateFormat {
        snowflake: "MM/DD/YYYY",
        pattern: "^([0-9]{2})/([0-9]{2})/([0-9]{4})$",
        groups: (3, 1, 2),
        two_digit_year: false,
        named_month: false,
        null_pattern: Some(r"^\d\d/\d\d/\d{4}[a-zA-Z]$"),
    },
    DateFormat {
        snowflake: "YYYY/MM/DD",
        pattern: r"^(\d{4})/(\d{1,2})/(\d{1,2})$",
        groups: (1, 2, 3),
        two_digit_year: false,
        named_month: false,
        null_pattern: Some(
            r"^\d{4}(-\d{1,2}-\d{1,2}|\.\d\d\.\d\d|/\d\d/\d\d[a-zA-Z])$|^ \d{4}/\d\d/\d\d $",
        ),
    },
    DateFormat {
        snowflake: "DD MON YYYY",
        pattern: "(?i)^ {0,3}([0-9]{1,2}) {0,3}(january|february|march|april|june|july|august|september|october|november|december|jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec) {0,3}([0-9]{1,4}) {0,3}$",
        groups: (3, 2, 1),
        two_digit_year: false,
        named_month: true,
        null_pattern: Some(
            "(?i)^([a-z]+ \\d{2} \\d{4}|\\d{1,3} [a-z]+ \\d{4}|\\d{2}  [a-z]+ \\d{4}|\\d{2} [a-z]+ \\d{2}\
             |\\d{1,2} [a-z]+ \\d{5}|\\d{2}[-/][a-z]+[-/]\\d{4}|\\d-[a-z]+-\\d{4}\
             |\\d{2}-[a-z]+-\\d{2}| \\d{2}-[a-z]+-\\d{4}\
             |\\d{2} [a-z]+ \\d{4}( \\d{1,2}|T\\d{2}):\\d{2}|\\d{4}-\\d{2}-\\d{2})$",
        ),
    },
    DateFormat {
        snowflake: "MMMM DD YYYY",
        pattern: "(?i)^(january|february|march|april|june|july|august|september|october|november|december|jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec) {1,3}([0-9]{1,2}) {1,3}([0-9]{4}|[0-9]{2}) {0,3}$",
        groups: (3, 1, 2),
        two_digit_year: false,
        named_month: true,
        null_pattern: Some(
            "(?i)^(\\d{2} [a-z]+ \\d{4}|[a-z]+ \\d{1,2} \\d{4}|[a-z]+ \\d{2} \\d{2}|[a-z]+ \\d{1,2}, \\d{4}\
             |[a-z]+ \\d{2},\\d{4}|[a-z]+-\\d{1,2}-\\d{4}|[a-z]+/\\d{2}/\\d{4}\
             |[a-z]+ \\d{3,4} \\d{4}| {1,3}[a-z]+ \\d{2} \\d{4}|\\d{4}-\\d{2}-\\d{2})$",
        ),
    },
];

/// Nanoseconds in a minute, for zone offsets.
pub const NANOS_PER_MINUTE: i64 = 60_000_000_000;

/// Letters a timestamp format may hold as literal text: none begins a Snowflake format element.
pub const LITERAL_FORMAT_LETTERS: &str = "BCEGIJKLNOQRVWXZbcegijklnoqrvwxz";

/// Punctuation a timestamp format may hold as literal text.
pub const LITERAL_FORMAT_PUNCTUATION: &str = "-:./,";

/// What a four-digit year reads, in place of YY in the pattern of recorded NULLs.
pub const FOUR_DIGIT_YEAR: &str = "([0-9]{4})";
/// Format elements in matching order, each with its field and the text pattern it reads.
pub const TIMESTAMP_FORMAT_ELEMENTS: &[(&str, TimestampField, &str)] = &[
    ("YYYY", TimestampField::Year, "([0-9]{4})"),
    ("YY", TimestampField::ShortYear, "([0-9]{2})"),
    (
        "MON",
        TimestampField::MonthName,
        "((?i:january|february|march|april|june|july|august|september|october|november|december|jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec))",
    ),
    ("HH24", TimestampField::Hour24, "([0-9]{1,2})"),
    ("HH12", TimestampField::Hour12, "([0-9]{1,2})"),
    ("MM", TimestampField::Month, "([0-9]{1,2})"),
    ("DD", TimestampField::Day, "([0-9]{1,2})"),
    ("MI", TimestampField::Minute, "([0-9]{1,2})"),
    ("SS", TimestampField::Second, "([0-9]{1,2})"),
    ("FF3", TimestampField::Fraction, "([0-9]{1,3})"),
    ("FF9", TimestampField::Fraction, "([0-9]{1,9})"),
    (
        "TZH:TZM",
        TimestampField::Offset,
        "([+-](?:0[0-9]|1[0-3]):[0-5][0-9]|[+-]14:00)",
    ),
    ("AM", TimestampField::Meridiem, "([AaPp][Mm])"),
    ("PM", TimestampField::Meridiem, "([AaPp][Mm])"),
];

/// A DATE from year, month and day numbers, normalising overflow: `duckdb.date_from_parts`.
pub const DATE_FROM_PARTS: &str = "duckdb.date_from_parts";
/// A nanosecond timestamp from a date and a time of day: `duckdb.timestamp_from_parts`.
pub const TIMESTAMP_FROM_PARTS: &str = "duckdb.timestamp_from_parts";
/// The dates whose every instant DuckDB's nanosecond timestamps hold.
pub const NANOSECOND_DATE_RANGE: (&str, &str) = ("1677-09-22", "2262-04-10");
/// DuckDB's current date as a call, which a select item's alias `CURRENT_DATE` cannot capture.
pub const DUCKDB_CURRENT_DATE: &str = "current_date()";
/// One millisecond clock for all Snowflake precision spellings, immune to a CURRENT_TIMESTAMP alias.
pub const DUCKDB_CURRENT_TIMESTAMP: &str = "date_trunc('ms', now())";
/// The precision a DATE is read at, as its midnight, when DATEDIFF counts units shorter than a day.
pub const MIDNIGHT_PRECISION: u8 = 0;

/// The lambda parameter holding a timestamp text read's trimmed text.
pub const TIMESTAMP_TRIMMED: &str = "timestamp_trimmed";
/// The lambda parameter holding a timestamp text read's ISO pattern groups.
pub const TIMESTAMP_GROUPS: &str = "timestamp_groups";
/// The lambda parameter holding the ISO groups' rebuilt clock text.
pub const TIMESTAMP_CLOCK: &str = "timestamp_clock";

/// The lambda parameter holding a literal format's groups, matched once.
pub const FORMAT_GROUPS: &str = "format_groups";

/// Snowflake's two-letter weekday prefixes in ISO order, Monday first, as a DuckDB list.
pub const WEEKDAY_PREFIXES: &str = "['mo','tu','we','th','fr','sa','su']";

/// The next or previous occurrence of a weekday.
pub const WEEKDAY_SHIFT: &str = "duckdb.weekday_shift";
