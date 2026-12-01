//! The rules of SQLite conversion: their names, the divergences they rely on, and how SQLite reads text.

use sqlbabel_diagnostics::failures::models::{ErrorKind, FailureMode};

/// The deepest tree conversion walks.
pub const MAX_TREE_DEPTH: usize = 128;
/// The rule reading a column of the relation a query reads.
pub const COLUMN_RULE: &str = "sqlite.column";
/// The rule writing a `VALUES` list of literals, each column of one storage class.
pub const VALUES_RULE: &str = "sqlite.values";
/// The rule writing a literal.
pub const LITERAL_RULE: &str = "sqlite.literal";
/// The rule writing integer arithmetic, which raises where SQLite's result leaves 64 bits.
pub const INTEGER_ARITHMETIC_RULE: &str = "sqlite.integer_arithmetic";
/// The rule writing real arithmetic.
pub const REAL_ARITHMETIC_RULE: &str = "sqlite.real_arithmetic";
/// The rule writing a comparison of two values of one storage class, or of an integer and a real one of them a literal.
pub const COMPARISON_RULE: &str = "sqlite.comparison";
/// The rule writing `AND`, `OR`, `NOT` and a value read as a condition.
pub const LOGIC_RULE: &str = "sqlite.logic";
/// The rule writing a `CAST`.
pub const CAST_RULE: &str = "sqlite.cast";
/// The rule writing a function call.
pub const FUNCTION_RULE: &str = "sqlite.function";
/// The rule writing text read as a number the way SQLite reads it.
pub const NUMBER_TEXT_RULE: &str = "sqlite.number_text";
/// The rule writing a query block over the fixture: its select list, `WHERE`, `ORDER BY` and `LIMIT`.
pub const QUERY_RULE: &str = "sqlite.query";
/// The rule writing text operators: `||`, `LIKE`, `GLOB` and the built-in collations.
pub const TEXT_RULE: &str = "sqlite.text";
/// The rule writing the bitwise operators.
pub const BITWISE_RULE: &str = "sqlite.bitwise";
/// The most significant digits decimal text may have for both engines to read it as the nearest double: SQLite's `sqlite3AtoF` rounds correctly from its first 19 digits.
pub const READ_REAL_DIGITS: usize = 19;
/// The node kinds whose two operands compare under the collating sequence one of them names directly, as the conversion writes them.
pub const COMPARING_KINDS: &[&str] = &[
    "eq",
    "neq",
    "lt",
    "lte",
    "gt",
    "gte",
    "is",
    "null_safe_eq",
    "null_safe_neq",
    "between",
];
/// The node kind of `COLLATE`.
pub const COLLATION_KIND: &str = "collation";
/// The node kinds that pass their one operand on unchanged, collating sequence and all: parentheses and unary `+`.
pub const TRANSPARENT_KINDS: &[&str] = &["paren", "pos"];
/// The node kind of `CASE`, which compares its operand to each `WHEN` under a collating sequence.
pub const CASE_KIND: &str = "case";
/// The node kind of a function call.
pub const FUNCTION_KIND: &str = "function";
/// The select clause holding the `WITH` relations, whose rows conversion reads apart.
pub const WITH_CLAUSE: &str = "with";
/// The scalar functions that compare their arguments under a collating sequence.
pub const COLLATING_FUNCTIONS: &[&str] = &["min", "max", "nullif"];
/// The divergence of integer arithmetic past 64 bits: SQLite returns a real, DuckDB raises.
pub const INTEGER_OVERFLOW_DIVERGENCE: &str = "integer_overflow_real";
/// A number beyond its type's range: SQLite's `integer overflow`.
const OVERFLOW: FailureMode = FailureMode {
    kind: ErrorKind::NumericOverflow,
    snowflake: &[],
};
/// An argument SQLite rejects, as a percentile's non-numeric input.
const INVALID_ARGUMENT: FailureMode = FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[],
};
/// A row a constraint refuses: SQLite's NOT NULL, UNIQUE, PRIMARY KEY or CHECK failure, DuckDB's `Constraint Error`.
const CONSTRAINT_VIOLATION: FailureMode = FailureMode {
    kind: ErrorKind::ConstraintViolation,
    snowflake: &[],
};
/// The failure modes each rule declares.
pub const FAILURE_MODES: &[(&str, &[FailureMode])] = &[
    (FUNCTION_RULE, &[OVERFLOW]),
    (AGGREGATE_RULE, &[OVERFLOW, INVALID_ARGUMENT]),
    (CONSTRAINT_RULE, &[CONSTRAINT_VIOLATION]),
    (JSON_ARGUMENT_RULE, &[INVALID_ARGUMENT]),
];
/// The rule writing rows or an index to a table its constraints or unique index hold, both engines refusing a statement that breaks one.
pub const CONSTRAINT_RULE: &str = "sqlite.constraint";
/// The rule writing an aggregate call.
pub const AGGREGATE_RULE: &str = "sqlite.aggregate";
/// SQLite's aggregate functions, other than `min` and `max`, which are aggregates only with one argument.
pub const AGGREGATE_FUNCTIONS: &[&str] = &[
    "avg",
    "count",
    "group_concat",
    "median",
    "percentile",
    "percentile_cont",
    "percentile_disc",
    "string_agg",
    "sum",
    "total",
];
/// What `percentile` divides its fraction by: it takes a percentage.
pub const PERCENT_SCALE: f64 = 100.0;
/// The characters SQLite's number reading skips as space, as a regular expression class.
pub const SPACE_CLASS: &str = "[ \\t\\n\\v\\f\\r]";
/// A number as SQLite's text-to-number reading accepts it, as a regular expression.
pub const NUMBER_PATTERN: &str = "[+-]?([0-9]+[.]?[0-9]*|[.][0-9]+)([eE][+-]?[0-9]+)?";
/// The largest integer whose double is exact, beyond which an integer and a real do not compare as doubles.
pub const EXACT_DOUBLE_INTEGER: i64 = 9_007_199_254_740_992;
/// The 26 ASCII capitals and their lower case, which SQLite's case folding alone changes.
pub const ASCII_UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
pub const ASCII_LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
/// The largest `zeroblob` size conversion writes, far below SQLite's and DuckDB's limits.
pub const MAX_ZEROBLOB: i64 = 1_000_000;
/// The largest offset or length DuckDB's `substring` takes, here the 32-bit signed limit inside it.
pub const SUBSTRING_LIMIT: i64 = 2_147_483_647;
/// The node kind of `%`, whose overflow and real operands SQLite computes as integers.
pub const MODULO_KIND: &str = "mod";
/// The node kind of `IS NOT`, the negated `IS`.
pub const NULL_SAFE_NEQ_KIND: &str = "null_safe_neq";
/// The node kind of `GLOB`, the case-sensitive pattern match.
pub const GLOB_KIND: &str = "glob";
/// The node kind of `<<`, the shift whose negative amount shifts right.
pub const LEFT_SHIFT_KIND: &str = "bitwise_left_shift";
/// Zero as a double, which both signed zeros equal.
pub const DOUBLE_ZERO: f64 = 0.0;
/// One as a double, which a logarithm's base must exceed.
pub const DOUBLE_ONE: f64 = 1.0;
/// A magnitude just below 2^63, under which a real truncates toward zero to a 64-bit integer.
pub const INTEGER_REAL_LIMIT: f64 = 9.2e18;
/// 2^51, the magnitude below which SQLite's `sqlite3RealSameAsInt` stores a whole real as an integer.
pub const WHOLE_REAL_LIMIT: f64 = 2_251_799_813_685_248.0;
/// 2^52, past which every double is whole and SQLite's `roundFunc` returns it unchanged.
pub const ROUND_EXACT_LIMIT: f64 = 4_503_599_627_370_496.0;
/// The most digits a 64-bit integer's magnitude has: 9223372036854775808 has 19.
pub const INTEGER_DIGITS: usize = 19;
/// The most significant decimal digits every double writes and reads back exactly, C's `DBL_DIG`.
pub const DOUBLE_EXACT_DIGITS: usize = 15;
/// The fewest arguments scalar `max` and `min` take; with one they are aggregates.
pub const EXTREME_MIN_ARGS: usize = 2;
/// The shift amount from which SQLite shifts every bit of a 64-bit integer out, either way.
pub const SHIFT_WIDTH: i64 = 64;
/// The least dropped digit that rounds the kept digits up, rounding half up.
pub const ROUND_UP_DIGIT: u64 = 5;
/// 10^17, the least 18-digit integer: 17 digits rounded up to it carry into a new leading digit.
pub const ROUNDED_DIGITS_CARRY: u64 = 100_000_000_000_000_000;
/// The significant digits SQLite's `%!.17g` writes a double with.
pub const SQLITE_REAL_DIGITS: i32 = 17;
/// The 14th to 16th of the 17 digits when `sqlite3FpDecode` may trim trailing zeros: all three 0.
pub const TRIMMABLE_ZEROS: &str = "000";
/// The node kind of a window call, whose aggregates do not aggregate the block's rows.
pub const WINDOW_KIND: &str = "window_function";
/// The node kind of a column reference.
pub const COLUMN_KIND: &str = "column";
/// The rule writing a window call.
pub const WINDOW_RULE: &str = "sqlite.window";
/// The window functions whose result is the same for rows of equal order keys, so ties among them change nothing.
pub const TIE_SAFE_WINDOWS: &[&str] = &["rank", "dense_rank", "percent_rank", "cume_dist"];

/// The rule converting a join of two relations.
pub const JOIN_RULE: &str = "sqlite.join";
/// The rule converting a subquery a `FROM` reads.
pub const SUBQUERY_RULE: &str = "sqlite.subquery";
/// The rule converting a `WITH` relation defined by a query.
pub const CTE_RULE: &str = "sqlite.cte";
/// The rule converting a compound select.
pub const COMPOUND_RULE: &str = "sqlite.compound";
/// The node kinds of a compound select.
pub const COMPOUND_KINDS: &[&str] = &["union", "intersect", "except"];
/// The field of an `IN` node holding its subquery.
pub const IN_QUERY_FIELD: &str = "query";
/// The arguments `lag` and `lead` take after the value: the offset and the default.
pub const OFFSET_ARGUMENTS: usize = 2;
/// The counts SQLite's `percentSort` settles by its first comparisons: two values, then three.
pub const SORT_PAIR: usize = 2;
pub const SORT_TRIPLE: usize = 3;
/// The field naming the window an `OVER` reads.
pub const WINDOW_NAME_FIELD: &str = "window_name";
/// The field an `OVER name` written without parentheses repeats its name in.
pub const WINDOW_ALIAS_FIELD: &str = "alias";
/// The compound operator that alone takes `ALL`.
pub const UNION_KIND: &str = "union";

/// The nodes that hold selects of their own, each naming the windows of its own `WINDOW` clause.
pub const OWN_WINDOW_KINDS: &[&str] = &[
    "select",
    "subquery",
    "exists",
    "union",
    "intersect",
    "except",
];
/// The largest magnitude up to which every integer is exactly a double, 2^53.
pub const DOUBLE_EXACT_INTEGER: u64 = 1 << 53;

/// The JSON functions `json_call` converts.
pub const JSON_FUNCTIONS: &[&str] = &[
    "json",
    "json_array",
    "json_array_insert",
    "json_array_length",
    "json_error_position",
    "json_extract",
    "json_group_array",
    "json_group_object",
    "json_insert",
    "json_object",
    "json_patch",
    "json_pretty",
    "json_quote",
    "json_remove",
    "json_replace",
    "json_set",
    "json_type",
    "json_valid",
];
/// The rule writing a JSON function, the `->` and `->>` operators and `json_each` and `json_tree`.
pub const JSON_RULE: &str = "sqlite.json";
/// The rule raising for a JSON function's argument SQLite rejects: a `json_object` label that is not text, a `json_array_insert` path to an object's member.
pub const JSON_ARGUMENT_RULE: &str = "sqlite.json_argument";
/// The rule writing a parameter marker bound to a value as DuckDB's `$n`, numbered in the order of SQLite's parameter numbers.
pub const PARAMETER_RULE: &str = "sqlite.parameter";
/// The node kind a bound marker becomes before conversion: its DuckDB number and the storage class of its value.
pub const BOUND_PARAMETER_KIND: &str = "bound_parameter";
/// SQLite's JSON aggregates, which `is_aggregate` routes to the aggregate rule.
pub const JSON_AGGREGATES: &[&str] = &["json_group_array", "json_group_object"];
/// The JSON table functions a `FROM` reads.
pub const JSON_TABLE_FUNCTIONS: &[&str] = &["json_each", "json_tree"];
/// The node kinds of `->` and `->>`.
pub const JSON_ARROW_KIND: &str = "j_s_o_n_extract";
pub const JSON_DOUBLE_ARROW_KIND: &str = "j_s_o_n_extract_scalar";
/// The deepest nesting conversion reads in a JSON document, far below SQLite's limit of 1000.
pub const MAX_JSON_DEPTH: usize = 100;
/// The most digits an array index in a JSON path conversion reads may have.
pub const MAX_JSON_INDEX_DIGITS: usize = 9;
/// The control characters whose `\u00XX` escape has a hexadecimal letter, which SQLite writes in lower case and DuckDB in upper case.
pub const LETTERED_CONTROLS: &[char] = &[
    '\u{b}', '\u{e}', '\u{f}', '\u{1a}', '\u{1b}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{1f}',
];
/// The literals DuckDB's JSON reader accepts beyond strict JSON, matched without regard to case: not a number and infinity.
pub const LENIENT_JSON_WORDS: &[&str] = &["infinity", "inf", "nan"];
/// DuckDB's `json_type` names and the names SQLite's `json_type` gives the same values; a boolean's name is its text.
pub const JSON_TYPE_NAMES: &[(&str, &str)] = &[
    ("BIGINT", "integer"),
    ("UBIGINT", "integer"),
    ("DOUBLE", "real"),
    ("VARCHAR", "text"),
];
/// DuckDB's `json_type` names that are SQLite's in upper case.
pub const JSON_LOWER_TYPES: &[&str] = &["OBJECT", "ARRAY", "NULL"];
/// The magnitudes from which and below which DuckDB's `to_json` writes a double without an exponent: 1e-6 and 1e21.
pub const JSON_FIXED_REALS: (f64, f64) = (1e-6, 1e21);
/// The arguments of one label and value of `json_object`, or one path and value of `json_set`.
pub const JSON_PAIR: usize = 2;
/// The arguments of `json_array_insert` converted: the document, one path and one value.
pub const ARRAY_INSERT_ARGUMENTS: usize = 3;
/// What SQLite raises for `json_array_insert` at a member of an object: the path names no array element.
pub const ARRAY_ELEMENT_ERROR: &str = "not an array element";
/// What SQLite raises for a `json_object` label that is not text, NULL included.
pub const JSON_LABEL_ERROR: &str = "json_object() labels must be TEXT";
/// The JSON integer `-0`, which DuckDB reads as 0 and SQLite keeps as written.
pub const NEGATIVE_ZERO_INTEGER: &str = "-0";
/// The `json_each` and `json_tree` columns SQLite numbers by its binary layout, which no rule computes.
pub const JSON_LAYOUT_COLUMNS: &[&str] = &["id", "parent"];

/// The date and time functions `date_call` converts.
pub const DATE_FUNCTIONS: &[&str] = &[
    "date",
    "time",
    "datetime",
    "julianday",
    "unixepoch",
    "strftime",
    "timediff",
];
/// Milliseconds in a day, the unit SQLite's `iJD` counts the Julian day in.
pub const DAY_MS: i64 = 86_400_000;
/// SQLite's `iJD` of the Unix epoch, 1970-01-01 00:00:00: Julian day 2440587.5.
pub const UNIX_EPOCH_JD_MS: i64 = 210_866_760_000_000;
/// The largest `iJD` SQLite's `validJulianDay` accepts, 9999-12-31 23:59:59.999.
pub const MAX_JD_MS: i64 = 464_269_060_799_999;
/// The `iJD` of 0001-01-01 00:00:00, from which DuckDB's timestamps write the calendar as SQLite does; SQLite writes earlier years as 0000 and below.
pub const MIN_STAMP_JD_MS: i64 = 148_731_163_200_000;
/// What `timediffFunc` adds to a difference before reading it as a date: the `iJD` of 0000-01-01 00:00:00.
pub const TIMEDIFF_BASE_JD_MS: i64 = 148_699_540_800_000;
/// The largest Julian day `setRawDateNumber` reads a number as, exclusive.
pub const MAX_JULIAN_DAY: f64 = 5_373_484.5;
/// The Unix seconds `autoAdjustDate` reads a number as: -4713-11-24 12:00:00 to 9999-12-31 23:59:59.
pub const UNIX_SECONDS_RANGE: (f64, f64) = (-210_866_760_000.0, 253_402_300_799.0);
/// The modifier units of SQLite's `aXformType`: name, the float limit on the count, and seconds per unit.
pub const DATE_UNITS: &[(&str, f32, f32)] = &[
    ("second", 4.6427e14, 1.0),
    ("minute", 7.7379e12, 60.0),
    ("hour", 1.2897e11, 3600.0),
    ("day", 5_373_485.0, 86400.0),
    ("month", 176_546.0, 2_592_000.0),
    ("year", 14_713.0, 31_536_000.0),
];
/// Text DuckDB's `CAST(... AS TIMESTAMP)` reads as the moment SQLite reads, its fields in range: a date, then optionally a time to the minute, second or millisecond.
pub const STAMP_PATTERN: &str =
    "[0-9]{4}-[0-9]{2}-[0-9]{2}([ T][0-9]{2}:[0-9]{2}(:[0-9]{2}([.][0-9]{1,3})?)?)?";
/// The DuckDB `strftime` specifier writing each `strftime` conversion of SQLite's alike, checked over the years 1 to 9999.
pub const STRFTIME_SPECIFIERS: &[(u8, &str)] = &[
    (b'd', "%d"),
    (b'f', "%S.%g"),
    (b'F', "%Y-%m-%d"),
    (b'G', "%G"),
    (b'H', "%H"),
    (b'I', "%I"),
    (b'j', "%j"),
    (b'm', "%m"),
    (b'M', "%M"),
    (b'p', "%p"),
    (b'R', "%H:%M"),
    (b'S', "%S"),
    (b'T', "%H:%M:%S"),
    (b'u', "%u"),
    (b'w', "%w"),
    (b'U', "%U"),
    (b'V', "%V"),
    (b'W', "%W"),
    (b'Y', "%Y"),
    (b'%', "%%"),
];
/// February, the last month SQLite's `computeJD` counts in the year before.
pub const FEBRUARY: i32 = 2;
/// The months of a year.
pub const MONTHS_IN_YEAR: i32 = 12;
/// The hour SQLite reads `24:00` as, the next day's midnight; an hour of the day is below it.
pub const MIDNIGHT_HOUR: i32 = 24;
/// The hour from which `%p` writes PM and `%I` counts again from 1.
pub const NOON_HOUR: i32 = 12;
/// The days every month has, past which `isDate` normalizes the date of a time string read alone.
pub const SAFE_DAY_OF_MONTH: i32 = 28;
/// The largest fraction of a second `parseHhMmSs` keeps.
pub const MAX_SECOND_FRACTION: f64 = 0.999;
/// The value of `E` in `computeYMD` from which the month falls in January or February.
pub const YMD_MONTH_WRAP: i32 = 14;
/// The days a `±YYYY-MM-DD` modifier adds, exclusive.
pub const SHIFT_DAYS: i32 = 31;
/// The lengths of the signed year before the `-` of a `±YYYY-MM-DD` modifier: four or five digits.
pub const SHIFT_YEAR_LENGTHS: [usize; 2] = [5, 6];
/// The text before the day of a `weekday N` modifier.
pub const WEEKDAY_PREFIX: &str = "weekday ";
/// The text before the unit of a `start of` modifier.
pub const START_PREFIX: &str = "start of ";
/// The text before the unit of an `end of` modifier.
pub const END_PREFIX: &str = "end of ";
/// The index of `month` in `DATE_UNITS`, which moves the calendar month.
pub const MONTH_UNIT: usize = 4;
/// The index of `year` in `DATE_UNITS`, which moves the calendar year.
pub const YEAR_UNIT: usize = 5;
/// The magnitude within which an `iJD` stays while modifiers run, so the next cannot overflow 64 bits.
pub const JD_GUARD: u64 = 1 << 62;
/// How near a double of seconds lies to whole milliseconds for C's `%.3f` and Rust's to write it alike.
pub const MILLISECOND_TOLERANCE: f64 = 1e-6;

/// The probe of a table's rows, named in a refusal; a case writes it as a probe with no catalogue.
pub const ROWS_PROBE: &str = "table rows";
/// The probe of the case's tables and views.
pub const TABLES_PROBE: &str = "tables";
/// The probe of a table's named indexes.
pub const INDEXES_PROBE: &str = "indexes";
/// The case's tables and views in both schemas on DuckDB, as kind, schema and name, as SQLite's probe reads `sqlite_schema`.
pub const TABLES_PROBE_QUERY: &str = "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, \
     CASE table_catalog WHEN 'temp' THEN 'temp' ELSE 'main' END AS schema_name, table_name AS name \
     FROM information_schema.tables WHERE table_catalog IN (current_database(), 'temp') ORDER BY ALL";
/// The rule writing a transaction statement of an effect case.
pub const TRANSACTION_RULE: &str = "sqlite.transaction";
/// The pragma whose setting decides whether SQLite enforces foreign keys, which conversion drops on the premise that it does not.
pub const FOREIGN_KEYS_PRAGMA: &str = "foreign_keys";
/// The rule writing a table, view or index definition of an effect case, or a change to one.
pub const DEFINITION_RULE: &str = "sqlite.definition";
/// The rule writing an `INSERT`, `UPDATE` or `DELETE` of an effect case, each value stored by its column's affinity.
pub const WRITE_RULE: &str = "sqlite.write";
/// The name an upsert's `DO UPDATE` reads the row it would have inserted by.
pub const EXCLUDED_TABLE: &str = "excluded";
/// What `ADD CHECK` names the table it rebuilds before renaming it to the altered one's name.
pub const REBUILT_SUFFIX: &str = "__rebuilt";
/// What `ADD CHECK` raises after `CONSTRAINT_REJECTED` where a row breaks the condition, before the table changes: SQLite's bare message.
pub const CHECK_REJECTED_ERROR: &str = "constraint failed";

/// The most characters a double's text has in SQLite or DuckDB, so bounds taking nothing from any text this long take nothing from a real's.
pub const REAL_TEXT_LENGTH: i64 = 32;
/// The widest field and the longest precision `printf` conversions are written for; beyond them SQLite may fail on the size of its buffer.
pub const PRINTF_LIMIT: i64 = 1000;
