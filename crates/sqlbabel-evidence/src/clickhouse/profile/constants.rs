//! How ClickHouse names its types, writes values in its text cells, and numbers its errors.

use sqlbabel_diagnostics::failures::models::ErrorKind;

/// Map cells captured as ordered pairs of text cells before object decoding.
pub(crate) const MAP_PAIRS: &str = "MAP_PAIRS_V1";

/// Local table and view fixtures: SQL words, engine names, columns and objects.
pub(crate) const EFFECT_WORDS: &[&str] = &[
    "CREATE",
    "ALTER",
    "TABLE",
    "TABLES",
    "VIEW",
    "INSERT",
    "INTO",
    "VALUES",
    "SELECT",
    "FROM",
    "WHERE",
    "AS",
    "DROP",
    "RENAME",
    "TO",
    "TRUNCATE",
    "EXCHANGE",
    "AND",
    "ATTACH",
    "DETACH",
    "UPDATE",
    "SET",
    "DELETE",
    "ENGINE",
    "MEMORY",
    "MERGETREE",
    "SETTINGS",
    "MUTATIONS_SYNC",
    "ENABLE_BLOCK_NUMBER_COLUMN",
    "ENABLE_BLOCK_OFFSET_COLUMN",
    "FORMAT",
    "CSV",
    "EXCEPT",
    "INPUT_FORMAT_DEFAULTS_FOR_OMITTED_FIELDS",
    "ORDER",
    "BY",
    "PRIMARY",
    "KEY",
    "PARTITION",
    "IN",
    "CLEAR",
    "MOVE",
    "REPLACE",
    "OR",
    "CLONE",
    "RESET",
    "SETTING",
    "MAX_PARTS_IN_TOTAL",
    "MAX_COMPRESS_BLOCK_SIZE",
    "SAMPLE",
    "TTL",
    "TODATE",
    "INTERVAL",
    "DAY",
    "QUERY",
    "TOTALS",
    "INDEX",
    "BOUNDS",
    "TYPE",
    "MINMAX",
    "GRANULARITY",
    "PROJECTION",
    "ORDERED",
    "POSITIVE",
    "ASSUME",
    "CODEC",
    "ZSTD",
    "FPC",
    "GCD",
    "FLOAT64",
    "EPHEMERAL",
    "MATERIALIZED",
    "ALL",
    "COLUMN",
    "ADD",
    "MODIFY",
    "DEFAULT",
    "COMMENT",
    "REMOVE",
    "CONSTRAINT",
    "CHECK",
    "MATERIALIZE",
    "SYNC",
    "INT32",
    "INT64",
    "UINT32",
    "STRING",
    "ITEMS",
    "ARCHIVE",
    "ID",
    "UNITS",
    "TOTAL",
    "LABEL",
];

/// The type of the input's row number in the `values()` structure.
pub const ORDINAL_TYPE: &str = "UInt32";
/// The keyword that opens a query's common table expressions.
pub const WITH_KEYWORD: &str = "WITH";
/// The keyword after `WITH` that lets a common table expression name itself.
pub const RECURSIVE_KEYWORD: &str = "RECURSIVE";
/// The characters a ClickHouse string literal escapes with a backslash.
pub const STRING_ESCAPED: &[char] = &['\\', '\''];

/// How the wrappers a recorded type loses start: they change neither its values nor their text.
pub const WRAPPER_STARTS: &[&str] = &["Nullable(", "LowCardinality("];
/// The canonical `DateTime` in the UTC zone, which writes the same text as the session's `DateTime`.
pub const DATETIME_UTC_TYPE: &str = "DATETIME('UTC')";
/// How a canonical `DateTime64` in the UTC zone ends after its precision.
pub const UTC_ZONE_END: &str = ",'UTC')";
/// The canonical `Nothing`, the type of a column of NULLs alone.
pub const NOTHING_TYPE: &str = "NOTHING";
/// The canonical `Int128`, read as a 38-digit decimal.
pub const INT128_TYPE: &str = "INT128";
/// The canonical name of `UInt128`, decoded as `Int128` is.
pub const UINT128_TYPE: &str = "UINT128";
/// The canonical name of the tuple the DuckDB writer holds an INTERVAL in.
pub const INTERVAL_TUPLE_TYPE: &str =
    "TUPLE(MONTHSNULLABLE(INT64),DAYSNULLABLE(INT64),MICROSNULLABLE(INT64))";
/// The type a column of interval tuples is recorded as, a name the policy's type patterns can spell.
pub const INTERVAL_RECORDED_TYPE: &str = "TUPLE<MONTHS INT64, DAYS INT64, MICROS INT64>";
/// The interval tuple's fields, in order.
pub const INTERVAL_FIELDS: [&str; 3] = ["months", "days", "micros"];
/// The nanoseconds in a microsecond.
pub const NANOS_PER_MICRO: i64 = 1_000;
/// The canonical `DateTime`, whole seconds.
pub const DATETIME_TYPE: &str = "DATETIME";
/// How a canonical `DateTime64` starts before its precision.
pub const DATETIME64_START: &str = "DATETIME64(";
/// How a canonical `Time64` starts before its precision.
pub const TIME64_START: &str = "TIME64(";
/// How a canonical `Decimal` starts before its precision and scale.
pub const DECIMAL_START: &str = "DECIMAL(";
/// How a canonical `FixedString` starts before its length.
pub const FIXED_STRING_START: &str = "FIXEDSTRING(";
/// How a canonical `Array` starts before its element type.
pub const ARRAY_START: &str = "ARRAY(";
/// How a canonical array's nullable element type starts, a wrapper that changes no element's text.
pub const NULLABLE_ELEMENT_START: &str = "NULLABLE(";
/// How a canonical tuple type starts.
pub const TUPLE_START: &str = "TUPLE(";
/// The name the comparator gives a recorded struct's unnamed field, before its position.
pub const UNNAMED_FIELD: &str = "_field_";
/// The canonical types kept as ClickHouse's text.
pub const TEXT_TYPES: &[&str] = &["STRING", "UUID", "IPV4", "IPV6"];
/// The canonical date types, written `YYYY-MM-DD`.
pub const DATE_TYPES: &[&str] = &["DATE", "DATE32"];
/// The most digits a decimal Arrow holds.
pub const MAX_DECIMAL_DIGITS: u8 = 38;
/// The most fraction digits of a second a microsecond timestamp holds.
pub const MICROSECOND_DIGITS: usize = 6;
/// The most fraction digits of a second a nanosecond timestamp holds, `DateTime64(9)` and `Time64(9)`.
pub const NANOSECOND_DIGITS: usize = 9;
/// A true `Bool` cell.
pub const TRUE_TEXT: &str = "true";
/// A false `Bool` cell.
pub const FALSE_TEXT: &str = "false";
/// What separates a decimal's fraction, and a timestamp's fraction of a second.
pub const DECIMAL_POINT: char = '.';
/// What ClickHouse writes between a DateTime's date and time with `date_time_output_format=iso`.
pub const ISO_TIME_START: char = 'T';
/// What ClickHouse writes after a DateTime with `date_time_output_format=iso`: the instant is in UTC.
pub const ISO_UTC_END: char = 'Z';
/// How a canonical zoned `DateTime` starts before its quoted zone.
pub const DATETIME_ZONED_START: &str = "DATETIME(";
/// The zone of an instant as Arrow and DuckDB's TIMESTAMPTZ write it.
pub const ARROW_UTC: &str = "UTC";
/// The characters of a finite float's text besides digits.
pub const FLOAT_MARKS: &[u8] = b"e+-.";
/// ClickHouse's text for the special float values, and the values they are; a NaN computed as 0/0 is written `-nan`.
pub const SPECIAL_FLOATS: &[(&str, f64)] = &[
    ("inf", f64::INFINITY),
    ("-inf", f64::NEG_INFINITY),
    ("nan", f64::NAN),
    ("-nan", f64::NAN),
];
/// The length of a date's text, `YYYY-MM-DD`, and where its dashes are.
pub const DATE_LENGTH: usize = 10;
pub const DATE_DASHES: &[usize] = &[4, 7];
/// The length of a clock's text, `hh:mm:ss`, and where its colons are.
pub const CLOCK_LENGTH: usize = 8;
pub const CLOCK_COLONS: &[usize] = &[2, 5];
/// February, the last month the civil-to-days count reckons in the year before.
pub const FEBRUARY: i64 = 2;
/// The hours of a day, minutes of an hour and seconds of a minute.
pub const HOURS_PER_DAY: i64 = 24;
pub const MINUTES_PER_HOUR: i64 = 60;
pub const SECONDS_PER_MINUTE: i64 = 60;
/// Microseconds in a second and in a day.
pub const MICROS_PER_SECOND: i64 = 1_000_000;
pub const MICROS_PER_DAY: i64 = 86_400_000_000;

/// The code of text a type does not read, whose kind depends on the type its message names.
pub const PARSE_TEXT_CODE: i64 = 6;
/// How that error's message starts, before the text quoted.
pub const PARSE_TEXT_START: &str = "Cannot parse string '";
/// What follows the quoted text, before the type read.
pub const PARSE_TEXT_TYPE_MARKER: &str = "' as ";
/// The canonical number types by name without arguments, whose unreadable text is number text.
pub const NUMBER_TYPES: &[&str] = &[
    "UINT8",
    "UINT16",
    "UINT32",
    "UINT64",
    "UINT128",
    "UINT256",
    "INT8",
    "INT16",
    "INT32",
    "INT64",
    "INT128",
    "INT256",
    "FLOAT32",
    "FLOAT64",
    "BFLOAT16",
    "DECIMAL",
    "DECIMAL32",
    "DECIMAL64",
    "DECIMAL128",
    "DECIMAL256",
];
/// The canonical timestamp types by name without arguments, whose unreadable text is timestamp text.
pub const TIMESTAMP_TYPES: &[&str] = &["DATETIME", "DATETIME64"];
/// The canonical `Bool`, whose unreadable text is boolean text.
pub const BOOL_TYPE: &str = "BOOL";
/// The kinds of the error codes a conversion may meet, other than [`PARSE_TEXT_CODE`]. Code 395 (FUNCTION_THROW_IF_VALUE_IS_NON_ZERO) is the DuckDB writer's throwIf guards, which raise where DuckDB rejects an argument.
pub const CODE_KINDS: &[(i64, ErrorKind)] = &[
    (153, ErrorKind::DivisionByZero),
    (72, ErrorKind::NumberText),
    (27, ErrorKind::NumberText),
    (38, ErrorKind::DateText),
    (41, ErrorKind::TimestampText),
    (70, ErrorKind::NumericOverflow),
    (407, ErrorKind::NumericOverflow),
    (321, ErrorKind::NumericOverflow),
    (69, ErrorKind::InvalidArgument),
    (12, ErrorKind::InvalidArgument),
    (349, ErrorKind::InvalidArgument),
    (36, ErrorKind::InvalidArgument),
    (395, ErrorKind::InvalidArgument),
    (43, ErrorKind::Compilation),
    (42, ErrorKind::Compilation),
    (46, ErrorKind::Compilation),
    (47, ErrorKind::Compilation),
    (53, ErrorKind::Compilation),
    (62, ErrorKind::Compilation),
    (386, ErrorKind::Compilation),
];

/// The digits of the decimal a `UInt128` reads as: DuckDB replays a UHUGEINT as `DECIMAL(39, 0)`.
pub const UINT128_DIGITS: u8 = 39;
