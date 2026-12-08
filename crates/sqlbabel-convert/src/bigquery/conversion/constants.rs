//! The rules of BigQuery conversion: their names, the errors they raise and the limits they keep.

use sqlbabel_diagnostics::failures::models::{ErrorKind, FailureMode};

/// The deepest tree conversion walks.
pub const MAX_TREE_DEPTH: usize = 128;
/// The rule writing the input fixture: a `UNION ALL` of one-row `SELECT`s of typed constants.
pub const FIXTURE_RULE: &str = "bigquery.fixture";
/// The rule writing a query block over the fixture: its select list, `WHERE` and `ORDER BY`.
pub const QUERY_RULE: &str = "bigquery.query";
/// The rule writing a literal.
pub const LITERAL_RULE: &str = "bigquery.literal";
/// The rule writing `CAST` and `SAFE_CAST`.
pub const CAST_RULE: &str = "bigquery.cast";
/// The rule writing `+`, `-`, `*`, `/` and unary minus, raising where BigQuery raises.
pub const ARITHMETIC_RULE: &str = "bigquery.arithmetic";
/// The rule writing the bitwise operators and shifts.
pub const BITWISE_RULE: &str = "bigquery.bitwise";
/// The rule writing comparisons, `IN`, `BETWEEN` and the `IS` tests.
pub const COMPARISON_RULE: &str = "bigquery.comparison";
/// The rule writing `AND`, `OR` and `NOT`.
pub const LOGIC_RULE: &str = "bigquery.logic";
/// The rule writing `CASE`, `IF`, `COALESCE`, `IFNULL` and `NULLIF`.
pub const CONDITIONAL_RULE: &str = "bigquery.conditional";
/// The rule writing a mathematical function call.
pub const MATH_RULE: &str = "bigquery.math";
/// The rule writing a `SAFE.` call or a `SAFE_` function, NULL where the plain call raises.
pub const SAFE_RULE: &str = "bigquery.safe";
/// The node kind of a function call.
pub const FUNCTION_KIND: &str = "function";
/// The name of the fixture's ordering column.
pub const ORDINAL_NAME: &str = "ordinal";
/// The qualifier of a call returning NULL instead of raising.
pub const SAFE_QUALIFIER: &str = "SAFE";
/// The prefix of the functions that return NULL instead of raising.
pub const SAFE_PREFIX: &str = "SAFE_";
/// The syntax key of a refused CAST of a number to STRING with a FORMAT clause.
pub const NUMBER_FORMAT_SYNTAX: &str = "cast_number_format";
/// The syntax key of any other refused CAST with a FORMAT clause.
pub const CAST_FORMAT_SYNTAX: &str = "cast_format";
/// The message of a guard raising BigQuery's FLOAT64 overflow, which DuckDB's kinds read as an overflow.
pub const FLOAT_OVERFLOW_ERROR: &str = "Overflow: double overflow";
/// The message of a guard raising BigQuery's INT64 overflow.
pub const INTEGER_OVERFLOW_ERROR: &str = "Overflow: int64 overflow";
/// The message of a guard raising BigQuery's NUMERIC overflow.
pub const NUMERIC_OVERFLOW_ERROR: &str = "Overflow: numeric overflow";
/// The message of a guard raising BigQuery's division by zero.
pub const DIVISION_BY_ZERO_ERROR: &str = "Division by zero";
/// The message of a guard raising for an argument outside a function's domain.
pub const DOMAIN_ERROR: &str = "argument rejected: floating point error in function";
/// The message of a guard raising for a negative shift count.
pub const SHIFT_ERROR: &str = "argument rejected: bitwise shift by negative offset";
/// The message of a guard raising for the square root of a negative number.
pub const SQRT_ERROR: &str = "argument rejected: argument to SQRT cannot be negative";
/// Decimal text BigQuery reads as a NUMERIC: a sign, digits with an optional point, an optional exponent, spaces around it.
pub const NUMERIC_PATTERN: &str =
    "[ \\t\\n\\r\\v\\f]*[+-]?([0-9]+[.]?[0-9]*|[.][0-9]+)([eE][+-]?[0-9]+)?[ \\t\\n\\r\\v\\f]*";
/// Text BigQuery reads as a FLOAT64: a decimal number, or `inf`, `infinity` or `nan` in any case, signed, spaces around it.
pub const FLOAT_PATTERN: &str = "(?i)[ \\t\\n\\r\\v\\f]*[+-]?([0-9]+[.]?[0-9]*([e][+-]?[0-9]+)?|[.][0-9]+([e][+-]?[0-9]+)?|inf|infinity|nan)[ \\t\\n\\r\\v\\f]*";
/// The message of a guard raising for text that is no INT64, FLOAT64 or NUMERIC.
pub const NUMBER_TEXT_ERROR: &str = "text rejected as a number";
/// The message of a guard raising for text that is no BOOL.
pub const BOOLEAN_TEXT_ERROR: &str = "Bad bool value: cannot cast to BOOL";
/// The message of a guard raising for a non-finite FLOAT64 cast to INT64 or NUMERIC.
pub const NONFINITE_ERROR: &str =
    "argument rejected: illegal conversion of non-finite floating point number";
/// The message of a guard raising for BYTES that are not UTF-8, cast to STRING.
pub const UTF8_ERROR: &str = "argument rejected: invalid cast of bytes to UTF8 string";
/// The characters BigQuery skips around a number it reads from text, as a regular expression class.
pub const SPACE_CLASS: &str = "[ \\t\\n\\r\\v\\f]";
/// The largest NUMERIC, 29 nines, a point and 9 nines.
pub const NUMERIC_MAX: &str = "99999999999999999999999999999.999999999";
/// The digits a NUMERIC keeps after the point.
pub const NUMERIC_SCALE: usize = 9;
/// The digits a NUMERIC keeps before the point.
pub const NUMERIC_WHOLE_DIGITS: usize = 29;
/// The largest shift count that leaves a bit: shifts of 64 or more give 0.
pub const SHIFT_WIDTH: i64 = 64;
/// Zero as a FLOAT64.
pub const DOUBLE_ZERO: f64 = 0.0;
/// One as a FLOAT64.
pub const DOUBLE_ONE: f64 = 1.0;
/// The exponent below which C's `%g` writes a number in scientific notation.
pub const GENERAL_SCIENTIFIC_BELOW: i64 = -4;
/// The node kind of `SAFE_CAST`.
pub const TRY_CAST_KIND: &str = "try_cast";
/// The node kind of `*`.
pub const MULTIPLY_KIND: &str = "mul";
/// The node kind of `<<`.
pub const LEFT_SHIFT_KIND: &str = "bitwise_left_shift";
/// The name of `IFNULL`, which takes exactly two arguments.
pub const IFNULL_NAME: &str = "IFNULL";
/// The arguments `IFNULL` takes.
pub const IFNULL_ARITY: usize = 2;
/// The name of `MOD`.
pub const MOD_NAME: &str = "MOD";
/// The name of `LEAST`.
pub const LEAST_NAME: &str = "LEAST";
/// The fewest items of a `WITH(...)` expression: the `WITH` keyword and its result.
pub const WITH_EXPRESSION_ITEMS: usize = 2;
/// The most arguments `ROUND` and `TRUNC` take after the number: the digit count and the rounding mode.
pub const ROUND_EXTRA_ARGUMENTS: usize = 2;
/// A number beyond its type's range.
const OVERFLOW: FailureMode = FailureMode {
    kind: ErrorKind::NumericOverflow,
    snowflake: &[],
};
/// Division or modulo by zero.
const DIVISION_BY_ZERO: FailureMode = FailureMode {
    kind: ErrorKind::DivisionByZero,
    snowflake: &[],
};
/// An argument outside a function's domain.
const INVALID_ARGUMENT: FailureMode = FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[],
};
/// Text that is not a number.
const NUMBER_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::NumberText,
    snowflake: &[],
};
/// Text that is not a BOOL.
const BOOLEAN_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::BooleanText,
    snowflake: &[],
};
/// The errors each rule raises where BigQuery raises the same kind.
pub const FAILURE_MODES: &[(&str, &[FailureMode])] = &[
    (ARITHMETIC_RULE, &[OVERFLOW, DIVISION_BY_ZERO]),
    (BITWISE_RULE, &[INVALID_ARGUMENT]),
    (
        CAST_RULE,
        &[OVERFLOW, NUMBER_TEXT, BOOLEAN_TEXT, INVALID_ARGUMENT],
    ),
    (
        MATH_RULE,
        &[OVERFLOW, DIVISION_BY_ZERO, INVALID_ARGUMENT, NUMBER_TEXT],
    ),
];
