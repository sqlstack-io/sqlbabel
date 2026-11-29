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
/// The failure modes each rule declares.
pub const FAILURE_MODES: &[(&str, &[FailureMode])] = &[
    (FUNCTION_RULE, &[OVERFLOW]),
    (AGGREGATE_RULE, &[OVERFLOW, INVALID_ARGUMENT]),
];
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

// JSON functions.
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

// Date and time functions.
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
