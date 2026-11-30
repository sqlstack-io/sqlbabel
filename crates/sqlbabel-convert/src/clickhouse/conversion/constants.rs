//! The ClickHouse conversion rules, the limits they keep to, and the errors their guards raise.

use sqlbabel_diagnostics::failures::models::{ErrorKind, FailureMode};

/// A query block: its source, filter, ordering and limit.
pub const SELECT_RULE: &str = "rule.clickhouse.select";
/// The input rows, `values('structure', ...)`, as a DuckDB `VALUES` list of the declared types.
pub const FIXTURE_RULE: &str = "rule.clickhouse.fixture";
/// `ORDER BY` with ClickHouse's NULL placement written out.
pub const ORDER_RULE: &str = "rule.clickhouse.order_by";
/// A column, or a select-list alias ClickHouse reads anywhere in its block.
pub const COLUMN_RULE: &str = "rule.clickhouse.column";
/// Number, string and NULL literals in their ClickHouse types.
pub const LITERAL_RULE: &str = "rule.clickhouse.literal";
/// `+`, `-`, `*` and their functions in ClickHouse's widened result type, wrapping at 64 bits as ClickHouse does.
pub const ARITHMETIC_RULE: &str = "rule.clickhouse.arithmetic";
/// `/`, `intDiv`, `%` and their variants: a zero divisor raises or gives the variant's value.
pub const DIVISION_RULE: &str = "rule.clickhouse.division";
/// Comparisons, giving a `UInt8` of 0 or 1.
pub const COMPARISON_RULE: &str = "rule.clickhouse.comparison";
/// `AND`, `OR`, `NOT`, `xor`, three-valued over numbers read as true when not zero.
pub const LOGIC_RULE: &str = "rule.clickhouse.logic";
/// `IS NULL`, `isNull`, `coalesce`, `ifNull`, `nullIf` and the other functions for NULLs.
pub const NULL_RULE: &str = "rule.clickhouse.nulls";
/// `if`, `multiIf`, `CASE`, `greatest`, `least` and `clamp` in the supertype of their values.
pub const CONDITIONAL_RULE: &str = "rule.clickhouse.conditional";
/// `BETWEEN` and `IN` lists.
pub const MEMBERSHIP_RULE: &str = "rule.clickhouse.membership";
/// Bit functions at the width of their operand types.
pub const BIT_RULE: &str = "rule.clickhouse.bits";
/// Conversions between number, text, date and boolean types, as ClickHouse's `toT`, `CAST` and their variants convert.
pub const CONVERSION_RULE: &str = "rule.clickhouse.conversion";
/// Rounding: `floor`, `ceil`, `round`, `roundBankers`, `trunc` and their kin.
pub const ROUNDING_RULE: &str = "rule.clickhouse.rounding";
/// Number functions DuckDB computes exactly as ClickHouse: `abs`, `sign`, `sqrt`, `gcd`, `isNaN` and kin.
pub const NUMBER_FUNCTION_RULE: &str = "rule.clickhouse.number_function";
/// `hex`, `bin`, `unhex`, `unbin` and `char` at the width of their operand types.
pub const ENCODING_RULE: &str = "rule.clickhouse.encoding";

/// The deepest tree conversion walks.
pub const MAX_TREE_DEPTH: usize = 200;
/// The most digits a DuckDB DECIMAL holds.
pub const MAX_DECIMAL_PRECISION: u8 = 38;
/// The most significant digits of a decimal literal DuckDB turns into a DOUBLE with one exact division, so correctly rounded.
pub const DOUBLE_EXACT_DIGITS: usize = 15;
/// The first and last `Date` ClickHouse stores; it clamps others.
pub const DATE_RANGE: (&str, &str) = ("1970-01-01", "2149-06-06");
/// The first and last `Date32`.
pub const DATE32_RANGE: (&str, &str) = ("1900-01-01", "2299-12-31");
/// The first and last `DateTime` in UTC.
pub const DATETIME_RANGE: (&str, &str) = ("1970-01-01 00:00:00", "2106-02-07 06:28:15");
/// The first and last `DateTime64` of at most microseconds, to the second.
pub const DATETIME64_RANGE: (&str, &str) = ("1900-01-01 00:00:00", "2299-12-31 23:59:59");

/// The error a zero integer divisor raises, as ClickHouse's code 153 names it.
pub const DIVISION_ERROR: &str = "Division by zero";
/// The error an argument a function rejects raises, as DuckDB's failure fragments name it.
pub const ARGUMENT_ERROR: &str = "argument rejected: the argument is outside the function's range";
/// The error text ClickHouse reads as no number raises.
pub const NUMBER_TEXT_ERROR: &str = "text rejected as a number: ClickHouse reads no number of the type here";
/// The error text raises when no rule shows how ClickHouse reads it; it names no failure kind.
pub const UNREAD_TEXT_ERROR: &str = "no rule reads this text as ClickHouse does";
/// The digits a plain integer conversion reads from text, wrapping its value into the target as ClickHouse does.
pub const WRAPPED_TEXT_DIGITS: u32 = 18;
/// Text ClickHouse reads as a signed integer in an `OrNull`, `OrZero` or `OrDefault` conversion: no space, no exponent.
pub const SIGNED_TEXT: &str = "[+-]?[0-9]+";
/// Text ClickHouse reads as an unsigned integer there: no `-`, not even before 0.
pub const UNSIGNED_TEXT: &str = "[+]?[0-9]+";
/// Text both engines read as the same `Float64`, correctly rounded and finite: ClickHouse reads no `inf` or `nan` there.
pub const FLOAT64_TEXT: &str = "[+-]?([0-9]{1,20}[.]?[0-9]{0,20}|[.][0-9]{1,20})([eE][+-]?[0-9]{1,2})?";
/// Text both engines read as the same finite `Float32`.
pub const FLOAT32_TEXT: &str = "[+-]?([0-9]{1,20}[.]?[0-9]{0,15}|[.][0-9]{1,15})([eE][+-]?[0-9])?";
/// The error a value its target type cannot hold raises.
pub const OVERFLOW_ERROR: &str = "Overflow: the value is outside the type";

/// A division by zero.
const DIVISION: FailureMode = FailureMode {
    kind: ErrorKind::DivisionByZero,
    snowflake: &[],
};
/// An overflow or a value its type cannot hold.
const OVERFLOW: FailureMode = FailureMode {
    kind: ErrorKind::NumericOverflow,
    snowflake: &[],
};
/// Text no number reads.
const NUMBER_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::NumberText,
    snowflake: &[],
};
/// An argument the function rejects.
const ARGUMENT: FailureMode = FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[],
};
/// Text no date reads.
const DATE_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::DateText,
    snowflake: &[],
};
/// Text no timestamp reads.
const TIMESTAMP_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::TimestampText,
    snowflake: &[],
};
/// Text no boolean reads.
const BOOLEAN_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::BooleanText,
    snowflake: &[],
};

/// How each rule's DuckDB SQL may fail as ClickHouse does; ClickHouse errors carry no Snowflake code.
pub const FAILURE_MODES: &[(&str, &[FailureMode])] = &[
    (DIVISION_RULE, &[DIVISION]),
    (ARITHMETIC_RULE, &[OVERFLOW]),
    (BIT_RULE, &[ARGUMENT]),
    (NUMBER_FUNCTION_RULE, &[ARGUMENT, OVERFLOW]),
    (ROUNDING_RULE, &[ARGUMENT, OVERFLOW]),
    (ENCODING_RULE, &[ARGUMENT]),
    (
        CONVERSION_RULE,
        &[
            NUMBER_TEXT,
            OVERFLOW,
            DATE_TEXT,
            TIMESTAMP_TEXT,
            BOOLEAN_TEXT,
            ARGUMENT,
        ],
    ),
];
