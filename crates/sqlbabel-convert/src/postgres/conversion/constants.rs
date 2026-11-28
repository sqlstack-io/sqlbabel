//! The PostgreSQL conversion rules, the functions they accept, and the errors their guards raise.

use sqlbabel_diagnostics::failures::models::{ErrorKind, FailureMode};

use crate::postgres::conversion::_helpers::support::typing::CastTarget;
use crate::postgres::conversion::models::PostgresType;

/// A query block: its source, filter, ordering and limit.
pub const SELECT_RULE: &str = "rule.postgres.select";
/// The input rows, `(VALUES ...) AS input(...)`, read as a parenthesised DuckDB `VALUES` list.
pub const FIXTURE_RULE: &str = "rule.postgres.fixture";
/// A column reference.
pub const COLUMN_RULE: &str = "rule.postgres.column";
/// A literal number, string, boolean or `NULL`, typed as PostgreSQL types it.
pub const LITERAL_RULE: &str = "rule.postgres.literal";
/// A cast whose source and target types DuckDB converts the same way, or with PostgreSQL's reading of text written out.
pub const CAST_RULE: &str = "rule.postgres.cast";
/// `+`, `-`, `*` and unary minus on exact numbers, which raise on integer overflow in both engines.
pub const ARITHMETIC_RULE: &str = "rule.postgres.arithmetic";
/// `+`, `-`, `*` and `/` on DOUBLE, raising on overflow, underflow and a zero divisor as PostgreSQL does.
pub const FLOAT_ARITHMETIC_RULE: &str = "rule.postgres.float_arithmetic";
/// `/` and `%` on integers: truncating, raising on a zero divisor, and `%` by -1 giving 0.
pub const DIVISION_RULE: &str = "rule.postgres.division";
/// `=`, `<>`, `<`, `<=`, `>`, `>=` and `IS [NOT] DISTINCT FROM` on values of one type family.
pub const COMPARISON_RULE: &str = "rule.postgres.comparison";
/// `AND`, `OR`, `NOT` and the truth tests `IS [NOT] TRUE`, `FALSE` and `UNKNOWN`.
pub const BOOLEAN_RULE: &str = "rule.postgres.boolean";
/// `IS [NOT] NULL`, `ISNULL` and `NOTNULL`.
pub const NULL_TEST_RULE: &str = "rule.postgres.null_test";
/// `[NOT] BETWEEN [SYMMETRIC]` on values of one type family.
pub const BETWEEN_RULE: &str = "rule.postgres.between";
/// `[NOT] IN` a list of values of one type family.
pub const IN_LIST_RULE: &str = "rule.postgres.in_list";
/// A simple or searched `CASE` whose results share one type.
pub const CASE_RULE: &str = "rule.postgres.case";
/// `&`, `|`, `#` and `~` on integers.
pub const BITWISE_RULE: &str = "rule.postgres.bitwise";
/// A function DuckDB has under the same or another name with the same results.
pub const SAME_FUNCTION_RULE: &str = "rule.postgres.same_function";
/// A number function such as SIGN, CEIL or ROUND, typed and rounded as PostgreSQL types and rounds it.
pub const NUMBER_FUNCTION_RULE: &str = "rule.postgres.number_function";
/// `ORDER BY` with the null ordering written out: PostgreSQL puts NULLs last ascending.
pub const ORDER_RULE: &str = "rule.postgres.order";

/// The most levels deep a statement may nest before conversion refuses it.
pub const MAX_TREE_DEPTH: usize = 128;
/// The most digits a decimal DuckDB holds.
pub const MAX_DECIMAL_PRECISION: u8 = 38;
/// The most significant digits a decimal has for DuckDB to cast it to DOUBLE by one exact division.
pub const DOUBLE_EXACT_DIGITS: usize = 15;

/// The error a DOUBLE operation raises for a finite result too large, as PostgreSQL's message reads.
pub const FLOAT_OVERFLOW_ERROR: &str = "value out of range: overflow";
/// The error a DOUBLE operation raises for a nonzero result too small, as PostgreSQL's message reads.
pub const FLOAT_UNDERFLOW_ERROR: &str = "value out of range: underflow";
/// The error a division by zero raises, which DuckDB's own messages also start with.
pub const DIVISION_ERROR: &str = "Division by zero";
/// A run of the characters PostgreSQL's input functions skip at either end, C's `isspace`, as an RE2 class.
pub const INPUT_SPACE: &str = r"[ \t\n\x0B\f\r]*";
/// Text both engines read as the same integer: a sign and at most 38 significant digits.
pub const PLAIN_INTEGER_TEXT: &str = "[+-]?0*[0-9]{1,38}";
/// Every integer spelling PostgreSQL may accept beyond plain digits, written loosely so no accepted text falls outside it.
pub const INTEGER_SPELLINGS: &str = "[+-]?(0[xXoObB][0-9a-fA-F_]+|[0-9][0-9_]*)";
/// What a raise for text PostgreSQL reads as no integer says after the text-not-a-number fragment.
pub const INTEGER_TEXT_ERROR: &str = "the text is no integer PostgreSQL reads";
/// The error integer text raises when no rule shows how PostgreSQL reads it.
pub const UNREAD_INTEGER_ERROR: &str = "no rule reads this text as PostgreSQL reads an integer";
/// Text both engines read as the same float, both rounding correctly: a sign, digits with at most one point, and an exponent.
pub const PLAIN_FLOAT_TEXT: &str = r"[+-]?([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]{1,4})?";
/// The special float spellings PostgreSQL and DuckDB both read alike.
pub const SPECIAL_FLOAT_TEXT: &str = "NaN|Infinity|-Infinity";
/// Every float spelling PostgreSQL may accept beyond those, written loosely: C's `strtod` also reads hex and NaN payloads.
pub const FLOAT_SPELLINGS: &str = r"[+-]?(([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]+)?|0[xX][0-9a-fA-F]*\.?[0-9a-fA-F]*([pP][+-]?[0-9]+)?|(?i:nan|inf|infinity)(\([0-9A-Za-z_]*\))?)";
/// What a raise for text PostgreSQL reads as no float says after the text-not-a-number fragment.
pub const FLOAT_TEXT_ERROR: &str = "the text is no float PostgreSQL reads";
/// The error float text raises when no rule shows how PostgreSQL reads it.
pub const UNREAD_FLOAT_ERROR: &str = "no rule reads this text as PostgreSQL reads a float";
/// The spellings of TRUE PostgreSQL's boolean input reads, lowered, and the shortest prefix of each it takes.
pub const TRUE_TEXTS: &[(&str, usize)] = &[("true", 1), ("yes", 1), ("on", 2), ("1", 1)];
/// The spellings of FALSE PostgreSQL's boolean input reads, lowered, and the shortest prefix of each it takes.
pub const FALSE_TEXTS: &[(&str, usize)] = &[("false", 1), ("no", 1), ("off", 2), ("0", 1)];
/// The error text cast to BOOLEAN raises when PostgreSQL reads no boolean from it; it names the cast to BOOL.
pub const BOOLEAN_TEXT_ERROR: &str = "the text cast to BOOL is no boolean PostgreSQL reads";
/// A UUID in the one spelling both engines read alike: 32 hex digits in groups of 8-4-4-4-12.
pub const PLAIN_UUID_TEXT: &str =
    "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}";
/// Every UUID spelling PostgreSQL may accept beyond that: hex digits in braces, a hyphen after any group of four.
pub const UUID_SPELLINGS: &str = r"\{?[0-9a-fA-F]{4}(-?[0-9a-fA-F]{4}){7}\}?";
/// The hex digits of a UUID.
pub const UUID_HEX_DIGITS: usize = 32;
/// What a raise for text PostgreSQL reads as no UUID says after the rejected-argument fragment.
pub const UUID_TEXT_ERROR: &str = "the text is no UUID PostgreSQL reads";
/// The error UUID text raises when no rule shows how PostgreSQL reads it.
pub const UNREAD_UUID_ERROR: &str = "no rule reads this text as PostgreSQL reads a UUID";
/// The length of a date written `YYYY-MM-DD`.
pub const DATE_TEXT_LENGTH: usize = 10;
/// The most digits a literal number may have, written or after its exponent, for a rule to read it.
pub const MAX_LITERAL_DIGITS: usize = 1000;
/// The error a square root of a negative number raises after the rejected-argument fragment, as PostgreSQL's message reads.
pub const NEGATIVE_ROOT_ERROR: &str = "cannot take square root of a negative number";
/// PostgreSQL's `RADIANS_PER_DEGREE`, as the DOUBLE literal it rounds to.
pub const RADIANS_PER_DEGREE: &str = "1.7453292519943295e-2";

/// The functions named for a type, such as `int4('42')`, which cast their one argument to it.
pub(crate) const CAST_FUNCTIONS: &[(&str, CastTarget)] = &[
    ("int2", CastTarget::Exact(PostgresType::SmallInt)),
    ("int4", CastTarget::Exact(PostgresType::Integer)),
    ("int8", CastTarget::Exact(PostgresType::BigInt)),
    ("float4", CastTarget::Exact(PostgresType::Real)),
    ("float8", CastTarget::Exact(PostgresType::Double)),
    ("numeric", CastTarget::Numeric),
    ("text", CastTarget::Exact(PostgresType::Text)),
    ("bool", CastTarget::Exact(PostgresType::Boolean)),
    ("date", CastTarget::Exact(PostgresType::Date)),
    ("uuid", CastTarget::Exact(PostgresType::Uuid)),
];

/// An overflow, which PostgreSQL raises with SQLSTATE 22003.
const OVERFLOW: FailureMode = FailureMode {
    kind: ErrorKind::NumericOverflow,
    snowflake: &[],
};
/// A division by zero, SQLSTATE 22012.
const DIVISION: FailureMode = FailureMode {
    kind: ErrorKind::DivisionByZero,
    snowflake: &[],
};
/// Text no number reads, SQLSTATE 22P02 for a number type.
const NUMBER_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::NumberText,
    snowflake: &[],
};
/// Text no boolean reads, SQLSTATE 22P02 for boolean.
const BOOLEAN_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::BooleanText,
    snowflake: &[],
};
/// Text no date reads.
const DATE_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::DateText,
    snowflake: &[],
};
/// An argument the function rejects, such as text no UUID reads.
const ARGUMENT: FailureMode = FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[],
};
/// How each rule's DuckDB SQL may fail as PostgreSQL does; PostgreSQL errors carry no Snowflake code.
pub const FAILURE_MODES: &[(&str, &[FailureMode])] = &[
    (ARITHMETIC_RULE, &[OVERFLOW]),
    (FLOAT_ARITHMETIC_RULE, &[OVERFLOW, DIVISION]),
    (DIVISION_RULE, &[DIVISION, OVERFLOW]),
    (SAME_FUNCTION_RULE, &[OVERFLOW]),
    (NUMBER_FUNCTION_RULE, &[OVERFLOW, ARGUMENT]),
    (
        CAST_RULE,
        &[OVERFLOW, NUMBER_TEXT, BOOLEAN_TEXT, DATE_TEXT, ARGUMENT],
    ),
];
