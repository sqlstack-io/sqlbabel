//! The ClickHouse conversion rules, the limits they keep to, and the errors their guards raise.

use sqlbabel_diagnostics::failures::models::{ErrorKind, FailureMode};
pub(crate) const LOW_CARDINALITY: &str = "LowCardinality";
pub(crate) const NUMBER_LITERAL: &str = "number";
pub(crate) const TYPE_DEFAULT: &str = "defaultValueOfTypeName";
pub(crate) const DECIMAL_OVERFLOW: &str = "isDecimalOverflow";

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
/// String operators and functions over UTF-8 text, with byte and code point positions kept separate.
pub const STRING_RULE: &str = "rule.clickhouse.strings";
/// ClickHouse rejects larger repeat counts with TOO_LARGE_STRING_SIZE.
pub const MAX_REPEAT: i128 = 1_000_000;
/// Compact JSON scalars with no escapes, floating-point rounding or numeric prefix ambiguity.
pub const JSON_SCALAR: &str =
    r#"(?:true|false|null|0|-?[1-9][0-9]{0,8}|"(?:[a-zA-Z ]*|-?[0-9]{1,9})")"#;
/// HTTP URLs with DNS names, optional numeric port, path, query and fragment, with no user info.
pub const HTTP_URL: &str = r"https?://(?:[a-z0-9-]+\.)+[a-z]+(?::[0-9]{1,5})?(?:/[a-zA-Z0-9_./%~-]*)?(?:\?[a-zA-Z0-9_.%&=+~-]*)?(?:#[a-zA-Z0-9_.%~-]*)?";
/// Four decimal octets without padding, as read by `IPv4StringToNum`.
pub const IPV4_TEXT: &str = r"(?:(?:[0-9]|[1-9][0-9]|1[0-9]{2}|2[0-4][0-9]|25[0-5])[.]){3}(?:[0-9]|[1-9][0-9]|1[0-9]{2}|2[0-4][0-9]|25[0-5])";
/// Binary, hexadecimal and dotted decimal representations of strings and numbers.
pub const ENCODING_RULE: &str = "rule.clickhouse.encoding";

/// The largest power of ten ClickHouse scales a rounded float by; a scale past it scales by [`SATURATED_SCALE`].
pub const MAX_SCALE_DIGITS: u128 = 19;
/// What ClickHouse scales a float by for a scale past [`MAX_SCALE_DIGITS`] digits: `UInt64`'s greatest value as a float, 2^64.
pub const SATURATED_SCALE: &str = "18446744073709551616";
/// `roundDuration`'s buckets: where each starts and the value it gives.
pub const DURATION_BUCKETS: &[(u16, u16)] = &[
    (1, 1),
    (10, 10),
    (30, 30),
    (60, 60),
    (120, 120),
    (180, 180),
    (240, 240),
    (300, 300),
    (600, 600),
    (1200, 1200),
    (1800, 1800),
    (3600, 3600),
    (7200, 7200),
    (18000, 18000),
    (36000, 36000),
];
/// `roundAge`'s buckets: where each starts and the value it gives.
pub const AGE_BUCKETS: &[(u16, u16)] = &[(1, 17), (18, 18), (25, 25), (35, 35), (45, 45), (55, 55)];

/// The widest integer type most rules take, in bits: ClickHouse's 64-bit types and narrower.
pub const MAX_INTEGER_BITS: u8 = 64;
/// The magnitude below which conversion holds a float's whole part as an integer.
pub const WHOLE_FLOAT_LIMIT: f64 = 1.0e18;
/// The digits of a `Decimal32`.
pub const DECIMAL32_PRECISION: u32 = 9;
/// The digits of a `Decimal64`.
pub const DECIMAL64_PRECISION: u32 = 18;
/// The most digits after the second of a `DateTime64` a rule holds: DuckDB keeps microseconds.
pub const MAX_DATETIME64_PRECISION: u32 = 6;
/// The digits after the second of a millisecond.
pub const MILLISECOND_DIGITS: u8 = 3;
/// The length of a date written `YYYY-MM-DD`.
pub const DATE_TEXT_LENGTH: usize = 10;
/// The length of a time of day written `hh:mm:ss`.
pub const CLOCK_TEXT_LENGTH: usize = 8;
/// The most digits of a constant float's whole part or fraction conversion reads at convert time.
pub const MAX_FLOAT_TEXT_DIGITS: usize = 20;
/// The most digits of a constant float's exponent conversion reads at convert time.
pub const MAX_EXPONENT_DIGITS: usize = 2;
/// The bits of the double -0.0.
pub const NEGATIVE_ZERO_BITS: u64 = 0x8000_0000_0000_0000;
/// The session's time zone, the one zone a rule reads.
pub const SESSION_ZONE: &str = "UTC";
/// The remainder operator as the division rules name it.
pub const REMAINDER: &str = "%";
/// Integer division as the division rules name it.
pub const INTEGER_DIVISION: &str = "intDiv";
/// The greatest whole magnitude below 10^15, under which both engines write a `Float64` in plain digits.
pub const PLAIN_FLOAT_WHOLE: i128 = 999_999_999_999_999;

/// The greatest `n` whose factorial a `UInt64` holds; ClickHouse raises past it.
pub const MAX_FACTORIAL: i128 = 20;
/// The argument below which `factorial` is 1: 0! and 1!, and ClickHouse gives a negative argument 1 too.
pub const FACTORIAL_ONE_BELOW: i128 = 2;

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
pub const NUMBER_TEXT_ERROR: &str =
    "text rejected as a number: ClickHouse reads no number of the type here";
/// The error text raises when no rule shows how ClickHouse reads it; it names no failure kind.
pub const UNREAD_TEXT_ERROR: &str = "no rule reads this text as ClickHouse does";
/// The error text ClickHouse reads as no date raises, as DuckDB's failure fragments name it.
pub const DATE_TEXT_ERROR: &str = "invalid date field format: ClickHouse reads no date here";
/// The error text ClickHouse reads as no date and time raises.
pub const TIMESTAMP_TEXT_ERROR: &str =
    "invalid timestamp field format: ClickHouse reads no date and time here";
/// Text both engines read as the same date, with an optional time of day ClickHouse reads without rolling it over.
pub const DATE_TIME_TEXT: &str =
    "[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])( ([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9])?";
/// Text both engines read as the same `DateTime64`: a date, with an optional time of day and at most six digits after the second.
pub const DATE_TIME64_TEXT: &str = "[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])( ([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]([.][0-9]{1,6})?)?";
/// The hours of a day, the minutes of an hour and the seconds of a minute, each the bound a time of day's field stays below.
pub const CLOCK_FIELD_LIMITS: (u32, u32, u32) = (24, 60, 60);
/// The zones other than the session's UTC a conversion takes, each with the first wall time from which DuckDB's ICU places every wall time at the instant ClickHouse does: hourly from 1900 to 2299, ClickHouse moves Asia/Kolkata's offset changes of 1906 and 1941 to 1945 to other hours than ICU.
pub const ZONES: &[(&str, &str)] = &[("Asia/Kolkata", "1946-01-01 00:00:00")];
/// The wall times a zoned `DateTime` reads from text, a day inside `DateTime`'s range of instants for any zone, so ClickHouse never clamps the instant.
pub const ZONED_DATETIME_WALLS: (&str, &str) = ("1970-01-02 00:00:00", "2106-02-06 00:00:00");
/// The wall times a zoned `DateTime64` reads from text, a day inside `DateTime64`'s range.
pub const ZONED_DATETIME64_WALLS: (&str, &str) = ("1900-01-02 00:00:00", "2299-12-30 00:00:00");
/// The epoch, a `DateTime64`'s zero, which ClickHouse also reads from empty text in every conversion.
pub const EPOCH: &str = "1970-01-01 00:00:00";
/// The `DateTime64` precision a conversion function takes when it names none.
pub const DEFAULT_DATETIME64_PRECISION: u8 = 3;
/// The error a float raises where no rule shows how ClickHouse writes it as text; it names no failure kind.
pub const FLOAT_WRITE_ERROR: &str = "no rule writes this float as ClickHouse does";
/// The magnitudes, from the least to below the greatest, both engines write a `Float64` in alike as plain digits, DuckDB adding `.0` to a whole one.
pub const PLAIN_FLOAT_TEXT: (&str, &str) = ("0.0001", "1000000000000000");
/// The digits a plain integer conversion reads from text, wrapping its value into the target as ClickHouse does.
pub const WRAPPED_TEXT_DIGITS: u32 = 18;
/// Text ClickHouse reads as a signed integer in an `OrNull`, `OrZero` or `OrDefault` conversion: no space, no exponent.
pub const SIGNED_TEXT: &str = "[+-]?[0-9]+";
/// Text ClickHouse reads as an unsigned integer there: no `-`, not even before 0.
pub const UNSIGNED_TEXT: &str = "[+]?[0-9]+";
/// Text both engines read as the same `Float64`: digits, correctly rounded, or `inf`, `infinity` or `nan` in any case, each with an optional sign.
pub const FLOAT64_TEXT: &str = "[+-]?(([0-9]{1,20}[.]?[0-9]{0,20}|[.][0-9]{1,20})([eE][+-]?[0-9]{1,2})?|[iI][nN][fF]([iI][nN][iI][tT][yY])?|[nN][aA][nN])";
/// Text both engines read as the same `Float32`, as [`FLOAT64_TEXT`] with fewer digits.
pub const FLOAT32_TEXT: &str = "[+-]?(([0-9]{1,20}[.]?[0-9]{0,15}|[.][0-9]{1,15})([eE][+-]?[0-9])?|[iI][nN][fF]([iI][nN][iI][tT][yY])?|[nN][aA][nN])";
/// Text a float pattern does not read whole that ClickHouse may still read as a float: with a digit or a point, which it reads as 0 alone, or starting as `inf` or `nan` does after any signs, as `++nan` does.
pub const FLOAT_UNREAD_TEXT: &str = "[0-9.]|^[+-]*([iI][nN][fF]|[nN][aA][nN])";
/// Text a `Decimal` pattern does not read whole that ClickHouse may still read: with a digit, a point or a sign, which it reads as 0 alone.
pub const DECIMAL_UNREAD_TEXT: &str = "[0-9.+-]";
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
