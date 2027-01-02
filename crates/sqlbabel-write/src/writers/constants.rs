//! Every approved known difference. A change here needs a reviewer's approval.

use crate::writers::models::KnownDifference;

/// ClickHouse's `/` fails on `NULL / 0`.
pub const NULL_OVER_ZERO: KnownDifference = KnownDifference {
    name: "NULL divided by zero",
    reason: "ClickHouse's `/` fails when NULL is divided by zero. Other warehouses return NULL. Any other number divided by zero still fails.",
    largest_gap: "none: no number changes",
};

/// ClickHouse's cast to a type that is not `Nullable` fails on NULL.
pub const CAST_NULL: KnownDifference = KnownDifference {
    name: "ClickHouse cast that fails on NULL",
    reason: "With ClickHouse's default settings, a cast to a type that is not `Nullable`, such as `CAST(x AS UInt64)`, fails when the value is NULL. A cast of a decimal, such as `toUInt8(x)`, can fail there too: ClickHouse keeps a number under each NULL, often 0, and that number may not fit the type. The SQL here returns NULL.",
    largest_gap: "none: no number changes, but an error can become NULL",
};

/// Databricks's `try_` functions and BigQuery's `SAFE_` ones do not fail when an answer is too large.
pub const NULL_WHEN_LARGE: KnownDifference = KnownDifference {
    name: "NULL for an answer too large",
    reason: "Databricks's `try_` functions, BigQuery's `SAFE_` ones and DuckDB's `TRY`, such as `try_divide` and `SAFE_ADD`, give NULL when an answer is too large for its type. The SQL here fails on such an answer, or returns the right number where its own type holds it.",
    largest_gap: "none: no number changes, but NULL can become an error or the right number",
};

/// PostgreSQL's `/` picks its decimals from the two values, which no other warehouse can do.
pub const QUOTIENT_DECIMALS: KnownDifference = KnownDifference {
    name: "decimals of a PostgreSQL divide",
    reason: "PostgreSQL picks how many decimals a divide keeps from the two values. The answer here keeps as many as fit, from 16 to 20, for every row.",
    largest_gap: "5e-17 of the exact answer, plus 5e-17",
};

/// PostgreSQL rounds a divide to decimals of its own before the rounding asked for.
pub const ROUNDED_TWICE: KnownDifference = KnownDifference {
    name: "PostgreSQL divide rounded twice",
    reason: "PostgreSQL first rounds `a / b` to about 16 digits, and then rounds that as asked. An answer with more digits that is just below a half or a whole number can become it first: `round(2004999999999999999::numeric / 1000000000000000000, 2)` is 2.01 there, and the exact answer rounds to 2.00. Rounded to tens, `round(4999999999999999999::numeric / 100000000000000, -5)` is 100000 there, and the exact answer rounds to 0. The SQL here rounds the exact answer once.",
    largest_gap: "1 in the last digit kept, which is 100000 when rounding to -5 digits, plus half a step of PostgreSQL's own divide where that has fewer decimals than were asked for",
};

/// BigQuery and PostgreSQL answer the square root of a decimal with a decimal, each with digits of its own.
pub const ROOT_DIGITS: KnownDifference = KnownDifference {
    name: "digits of a decimal's square root",
    reason: "BigQuery and PostgreSQL keep a fixed number of decimals of the square root of a decimal: 9 on BigQuery, where the last one can be 1 off for a number of more than 8 digits before the point, and about 16 digits or more on PostgreSQL. The SQL here gives a 64-bit floating-point number, which holds about 16 digits. Only from BigQuery to PostgreSQL is it a decimal too, whose 9th decimal is always the right one.",
    largest_gap: "from BigQuery to PostgreSQL 0.000000001; elsewhere 0.0000000000000002 of the root, plus 0.0000000015 from BigQuery or half a step of the last decimal from PostgreSQL",
};

/// PostgreSQL picks the decimals of a decimal's power from the value.
pub const DROPPED_POWER_DIGITS: KnownDifference = KnownDifference {
    name: "PostgreSQL drops last digits of a power",
    reason: "PostgreSQL rounds a power of a decimal to about 16 digits, and never to fewer decimals than the column has. 99999999.99 squared is 9999999998000000.0001, and PostgreSQL gives 9999999998000000.00. The SQL here keeps every digit.",
    largest_gap: "0.0000000000000005 of the power",
};

/// ClickHouse works out 38-digit adds, subtracts and multiplies in 128 bits without checking every step.
pub const WRAPPED: KnownDifference = KnownDifference {
    name: "ClickHouse answer that wrapped round",
    reason: "ClickHouse returns a wrong number, with no error, when a step of a 38-digit calculation does not fit in 128 bits, or when a whole number passes the end of its type. The answer here is the right number, or an error when it is too large for its type.",
    largest_gap: "any size, but only where ClickHouse's own answer is wrong",
};

/// ClickHouse's `gcd` and `lcm` fail on numbers that have an answer.
pub const COMMON_FAILS: KnownDifference = KnownDifference {
    name: "ClickHouse gcd or lcm that fails",
    reason: "ClickHouse's `gcd` and `lcm` fail with \"division by zero\" when a side is 0. They fail with \"out of range\" on a type's smallest number beside -1, and on the smallest and largest numbers of a signed answer of 64 bits or more. The SQL here gives the right number: `gcd(0, 5)` is 5, and `lcm(0, 5)` is 0.",
    largest_gap: "none: no number changes, but an error can become the right number",
};

/// ClickHouse's `%` of two signed columns fails on a remainder of 0.
pub const REMAINDER_FAILS: KnownDifference = KnownDifference {
    name: "ClickHouse remainder that fails",
    reason: "ClickHouse's `%` of two signed columns fails on the smallest number of the first column's type when the second is -1, such as -9223372036854775808 in an Int64. Nothing is left there, so the SQL here gives 0.",
    largest_gap: "none: no number changes, but an error can become the right number, 0",
};

/// Databricks's `pmod` adds two negative whole numbers without checking the sum.
pub const WRAPPED_PMOD: KnownDifference = KnownDifference {
    name: "Databricks pmod that wrapped round",
    reason: "Databricks's `pmod` adds the divisor to a negative remainder. When both are negative INT or BIGINT numbers and the sum does not fit the type, it returns a wrong number with no error: `pmod(-1, -2147483648)` is 2147483647. The answer here is the right number, -1.",
    largest_gap: "any size below the divisor's, but only where Databricks's own answer is wrong",
};

/// ClickHouse rounds an unsigned whole number down when the right answer does not fit its type.
pub const ROUNDED_DOWN: KnownDifference = KnownDifference {
    name: "ClickHouse rounded down on unsigned overflow",
    reason: "ClickHouse rounds an unsigned whole number down, with no error, when rounding it up would not fit its type: 255 to tens is 250. The answer here is the right number, such as 260.",
    largest_gap: "one step of the rounding, such as 10 for tens, before a calculation uses it, and only where ClickHouse's own answer is wrong",
};

/// Warehouses fail at different sizes when an answer does not fit its type. Named even where only exact SQL is allowed: no number changes.
pub const TOO_LARGE: KnownDifference = KnownDifference {
    name: "answer too large for its type",
    reason: "The types allow an answer with more digits than its own type holds. For such an answer one warehouse may fail where another returns the right number, or the NULL of another value in the same calculation.",
    largest_gap: "none: no number changes",
};

/// PostgreSQL and BigQuery answer in types wider than 38 digits, which other warehouses do not have. Named even where only exact SQL is allowed: no number changes.
pub const TOO_LARGE_ELSEWHERE: KnownDifference = KnownDifference {
    name: "answer too large for the other warehouse",
    reason: "The source's type holds more digits than the other warehouse has. Every decimal is kept, and an answer with too many digits before the point fails there.",
    largest_gap: "none: no number changes",
};

/// Snowflake and ClickHouse can round a calculated number past 38 digits to one of the other sign.
pub const WRAPPED_ROUNDING: KnownDifference = KnownDifference {
    name: "rounding past 38 digits that wrapped round",
    reason: "A decimal calculation on Snowflake or ClickHouse can give a few more digits than its type says. When such a number is rounded in 128 bits, the answer can come back with the other sign and other digits, without an error. The answer here is the right number, or an error when it has too many digits.",
    largest_gap: "any: the source's own answer is wrong there",
};

/// Warehouses do different things with an answer outside what floating point holds. Named even where only exact SQL is allowed: no other number changes.
pub const FLOAT_LIMITS: KnownDifference = KnownDifference {
    name: "outside what floating point holds",
    reason: "An answer too large for floating point is infinity on some warehouses and an error on others. One too close to zero is zero, except on PostgreSQL, where it is an error. A `hypot` whose exact answer is just past the largest number may be that number on one and infinity on another. Every other answer is the same.",
    largest_gap: "none where both answers are inside the limits. Past them, one side is infinity, zero or an error. For a `hypot` it can be infinity beside the largest number, which is at most 2 steps short of the exact answer",
};

/// BigQuery can give a zero the other sign. Named even where only exact SQL is allowed: 0 and -0 are equal, and no other number changes.
pub const ZERO_SIGN: KnownDifference = KnownDifference {
    name: "sign of a zero on BigQuery",
    reason: "BigQuery works a calculation out once for each value a stored column repeats, and can then give every zero among the answers one sign: 0 where the answer is -0, or -0 where it is 0. The two are equal in every comparison.",
    largest_gap: "none: only 0 against -0",
};

/// An infinity takes the sign of the zero that gave it.
pub const ZERO_SIGN_INSIDE: KnownDifference = KnownDifference {
    name: "number changed by the sign of a zero on BigQuery",
    reason: "BigQuery can give a zero the other sign, where a stored column repeats its values. A calculation that gives infinity for zero, such as `IEEE_DIVIDE(1, ROUND(x))`, then gives infinity where the answer is minus infinity, or the other way round.",
    largest_gap: "infinity against minus infinity, and what is calculated with it. Every other answer is the same",
};

/// Snowflake, DuckDB, BigQuery and Databricks can answer without noticing a divide by zero.
pub const MISSED_ZERO: KnownDifference = KnownDifference {
    name: "divide by zero that went unnoticed",
    reason: "Snowflake can return NULL or 0 without noticing a divide by zero beside a value that is NULL or zero in every row, DuckDB can return NULL without noticing one beside a value that is NULL for a whole block of rows, and BigQuery and Databricks can return NULL without noticing one beside a NULL. It depends on how the table is stored and how large it is. The SQL here always fails on a divide by zero.",
    largest_gap: "none: no number changes, but NULL or 0 can become an error",
};

/// Snowflake, BigQuery and PostgreSQL can answer NULL without noticing that a square root beside a NULL fails.
pub const MISSED_ROOT: KnownDifference = KnownDifference {
    name: "square root of a negative number that went unnoticed",
    reason: "Snowflake, BigQuery and PostgreSQL can return NULL for a calculation with a NULL on one side without noticing that a square root on the other side is of a negative number. It depends on how the table is stored and how the query is written. The SQL here always fails on such a root.",
    largest_gap: "none: no number changes, but NULL can become an error",
};

/// Snowflake, BigQuery and Databricks can answer NULL without noticing that one side of a divide is too large beside a NULL.
pub const MISSED_LARGE: KnownDifference = KnownDifference {
    name: "number too large that went unnoticed",
    reason: "Snowflake, BigQuery and Databricks can return NULL for a divide or a remainder without noticing that one of its numbers is too large for its type. All three can miss the number being divided where the divisor is NULL, or a zero that the query turns into NULL. Snowflake and BigQuery can also miss the divisor where the number being divided is NULL. Snowflake was seen to do it for decimals and BigQuery for `/`, `MOD` and `DIV`, in a table of one row, and Databricks on values written in the query. The translated SQL may fail where the source returns NULL.",
    largest_gap: "none: no number changes, but NULL can become an error",
};

/// A failure that the source notices can disappear under a divisor that becomes NULL.
pub const HIDDEN_LIMITS: KnownDifference = KnownDifference {
    name: "NULL where a side does not fit in floating point",
    reason: "BigQuery and PostgreSQL fail when a side of a divide is too large for floating point, and PostgreSQL also when it is too close to zero. Elsewhere that side becomes infinity or zero, and the divide goes on: over a zero that `NULLIF` turns into NULL, or beside NULL, its answer is NULL and nothing fails.",
    largest_gap: "none in numbers: the answer is NULL where the source fails",
};

/// A divide that is too large below zero is an error on BigQuery. Elsewhere it is minus infinity, whose square root is NULL here.
pub const ROOT_PAST_LIMITS: KnownDifference = KnownDifference {
    name: "NULL for the square root of a divide too large below zero",
    reason: "BigQuery fails when a divide is too large for floating point, even inside `SAFE.SQRT`. Snowflake, Databricks, ClickHouse and DuckDB answer minus infinity, which is below zero, so the square root is NULL. Every other answer is the same.",
    largest_gap: "none: no number changes, but an error can become NULL",
};

/// No warehouse promises the last digits of a power, so no two of them always agree.
pub const POWER_DIGITS: KnownDifference = KnownDifference {
    name: "last digits of a power",
    reason: "Warehouses do not agree on the last digits of a power, and none promises them. The limits are the most that was measured on real warehouses, and not a promise. 0, infinity, NaN, NULL and errors are the same.",
    largest_gap: "measured: 2 neighbouring 64-bit floating-point numbers, 3 when one side is ClickHouse, or 90 (about the 14th digit) when one side is ClickHouse and the size of the number raised is within 0.0625 of 1",
};

/// The last digits of the other maths functions differ too.
pub const MATHS_DIGITS: KnownDifference = KnownDifference {
    name: "last digits of a maths function",
    reason: "Warehouses do not agree on the last digits of functions such as `hypot`, `log1p`, `sec`, `erf` and `gamma`, and none promises them. The limits are the most that was measured on real warehouses, and not a promise. 0, infinity, NaN, NULL and errors are the same, except that a `hypot` one or two steps past the largest number may be that number and not infinity.",
    largest_gap: "measured: 4 neighbouring 64-bit floating-point numbers, at most 2 on each side. For gamma 15, for its logarithm and `erfc` 6, and for the logarithm of gamma below zero also 0.0000000000006. For a secant or cosecant of 10^12 or more in size, of an angle above 1, up to 150,002 (about the 11th digit) are allowed when one side is Snowflake, DuckDB or Databricks, and 300,000 when both are. The most measured on one side was 143,270, and Databricks loses these digits only on stored rows",
};

/// The last digits of a sum depend on the order its numbers are added in, which no warehouse promises.
pub const LENGTH_DIGITS: KnownDifference = KnownDifference {
    name: "last digits of a vector's length",
    reason: "The length of a list is a sum, and its last digits depend on the order the numbers are added in, which differs between warehouses. The longer the list, the more of them can differ. 0, infinity, NaN, NULL and errors are the same.",
    largest_gap: "for a list of n numbers, about 2n neighbouring 64-bit floating-point numbers for the sum of sizes or of squares, and n for the root of the squares: for 1,000 numbers, about the 13th digit. A sum of squares can be up to n more off where squares are below 2.3e-308",
};

/// What is refused where a calculation uses a power or a maths function, whose last digits it could make larger.
pub(crate) const POWER_INSIDE: &str = "calculating with a power or a maths function";
/// What is refused where a calculation uses a rounding whose wrong number `WRAPPED_ROUNDING` replaces, since that difference only explains the rounding's own answer.
pub(crate) const REMAINDER_FAILS_INSIDE: &str =
    "calculating with a ClickHouse remainder that may fail";
pub(crate) const WRAPPED_INSIDE: &str = "calculating with a rounding that may wrap round";
/// What is refused where a calculation would turn that 0 into another number, which `MISSED_ZERO` does not cover.
pub(crate) const UNNOTICED_INSIDE: &str =
    "calculating with a multiply that may miss a divide by zero";
/// What is refused where the NULL that a difference allows in place of a failure would be skipped and an ordinary number take its place.
pub(crate) const NULL_SKIPPED: &str = "a function that would skip a NULL that stands for a failure";
/// What is refused where a number too large for floating point is an error on one warehouse, and minus infinity on another, whose square root would then be NULL.
pub(crate) const NULL_PAST_LIMITS: &str =
    "a square root that is NULL below zero, of a calculation that can be too large";
/// What is refused where a remainder uses a number whose last bit may differ. Beside a multiple of the divisor that bit moves the answer by almost the whole divisor.
pub(crate) const LAST_BIT_INSIDE: &str = "a remainder of a ClickHouse number of 20 digits or more";
/// What is refused where the divisor is a written 0 that becomes NULL. Most warehouses then answer NULL without noticing that the other side is too large, and the SQL here would fail.
pub(crate) const OVER_NULL: &str = "dividing a calculation that can be too large by a written zero";
/// What is refused where a replacement for NaN fails for a row that does not need it on one warehouse and not on the other.
pub(crate) const REPLACEMENT_FAILS: &str =
    "a replacement that can fail for a row that does not need it";
/// What is refused on Databricks, which works out both steps as one and loses the NULL of the inner one.
pub(crate) const REGROUPED: &str = "calculating with an answer that is NULL when it is too large";

/// ClickHouse rounds a number of 20 digits or more twice on its way to floating point.
pub const LONG_DIGITS: KnownDifference = KnownDifference {
    name: "last bit of a long ClickHouse number",
    reason: "ClickHouse rounds a number of 20 digits or more twice when it makes a floating-point number of it: first to 64 bits, then to 53. The answer here rounds it once, which is closer to the number.",
    largest_gap: "4.5e-16 of the converted number, before the calculation uses it",
};

/// Warehouses round a floating-point number beside a half in different ways, and some have no short SQL for another's way.
pub const ROUNDED_HALVES: KnownDifference = KnownDifference {
    name: "halves of a floating-point number rounded to decimals",
    reason: "A number such as 2.675 is stored as a little less. BigQuery rounds the stored number and Databricks the text it shows, while Snowflake and DuckDB multiply it by a power of ten first. So a number beside a half can go up on one and down on another. The SQL here rounds in the other warehouse's own way, and a zero may lose or keep its minus sign. A number of 16 or more digits, counting the decimals kept, can also come back as its neighbour. Databricks rounds to hundreds and up by a text of the number, and from 9007199254740992 on that text depends on whether the row is stored or written in the query: `round(4.935945191598065e16, -2)` of a stored row is 4.93594519159807e16, and the stored number itself rounds to 4.93594519159806e16. Every other number is the same.",
    largest_gap: "1 in the last digit kept, or one neighbouring 64-bit floating-point number where that is more",
};

/// The most digits every warehouse's decimal holds.
pub(crate) const MAX_PRECISION: u8 = 38;
/// The digits of a BIGNUMERIC, the widest decimal of any.
pub(crate) const MOST_DIGITS: u8 = 76;
/// The fewest digits before the point an answer may be narrowed to: what a 64-bit whole number holds.
pub(crate) const FEWEST_WHOLE: u8 = 18;
/// The fewest decimals that may stand in for PostgreSQL's.
pub(crate) const FEWEST_DECIMALS: u8 = 16;
/// The most: as many as PostgreSQL keeps for `1 / 3`.
pub(crate) const MOST_DECIMALS: u8 = 20;
/// The most bits a whole number has on any warehouse.
pub(crate) const LARGEST_WHOLE: u16 = 256;
/// Zero in floating point.
pub(crate) const NOTHING: f64 = 0.0;
