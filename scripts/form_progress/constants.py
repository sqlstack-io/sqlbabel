"""Where requirements and answers live, and the words progress is shown in."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_requirements.constants import ADD, MULTIPLY, QUOTIENT, SUBTRACT

WAREHOUSES: tuple[str, ...] = (
    "snowflake",
    "databricks",
    "bigquery",
    "postgres",
    "clickhouse",
    "duckdb",
)
SNOWFLAKE: str = "snowflake"
DATABRICKS: str = "databricks"
BIGQUERY: str = "bigquery"
UPPER_CASE_NAMES: frozenset[str] = frozenset({"snowflake"})
FORM_DIRECTORY: str = "coverage/forms"
REQUIREMENTS_DIRECTORY: str = "coverage/forms/requirements"
ANSWERS_DIRECTORY: str = "coverage/forms/answers"
PROGRESS_FILE: str = "coverage/forms/progress.toml"

SHOW_FORMS: str = "target/debug/show-forms"

BY_VALUE: str = "by value"
OPERANDS: str = "operands"
WHOLE: str = "whole"
DECIMAL: str = "decimal"
FLOAT: str = "float"
DIVIDE: str = "exact divide"
WHOLE_DIVIDE: str = "whole-number divide"
REMAINDER: str = "remainder"
DIVIDES: tuple[str, ...] = (DIVIDE, WHOLE_DIVIDE, REMAINDER)
REST_SIGN: str = "sign"
DIVIDEND_SIGN: str = "the dividend's"
NEVER_NEGATIVE: str = "never negative"
SUM_WRAPS: str = "negative when both are, or wraps"
NEGATE: str = "negate"
ABSOLUTE: str = "absolute value"
ABSOLUTE_WHOLE: str = "absolute value of a whole number"
ABSOLUTE_FLOAT: str = "absolute value of a floating-point number"
SIGN: str = "sign"
SIGN_FLOAT: str = "sign of a floating-point number"
SQUARE_ROOT: str = "square root"
BELOW_ZERO: str = "below_zero"
WHOLE_ROOTS: tuple[float, ...] = (4.0, 2.0, 0.25)
SQUARE_REMAINDERS: range = range(-31, 34, 8)
GREATEST: str = "greatest"
LEAST: str = "least"
GREATEST_FLOAT: str = "greatest floating-point number"
LEAST_FLOAT: str = "least floating-point number"
EXTREMES: tuple[str, ...] = (GREATEST, LEAST)
FLOAT_EXTREMES: tuple[str, ...] = (GREATEST_FLOAT, LEAST_FLOAT)
NULLS: str = "nulls"
SKIPPED: str = "skipped"
WINS: str = "wins"
NAN: str = "nan"
NO_NAN: str = "none"
ROUND: str = "round"
DIGITS: str = "digits"
SAME_VALUE: str = "same value"
NEGATE_WHOLE: str = "negate a whole number"
ROUND_WHOLE: str = "round a whole number"
AS_DECIMAL: str = "whole number as a decimal"
HIDES: str = "hides"
BESIDE_ZERO: str = "beside zero or NULL"
MAY_HIDE: str = "failure that may go unnoticed"
WHOLE_OPERATIONS: dict[str, str] = {
    "add whole numbers": ADD,
    "subtract whole numbers": SUBTRACT,
    "multiply whole numbers": MULTIPLY,
}
FLOAT_DIVIDE: str = "divide floating-point numbers"
FLOAT_OPERATIONS: dict[str, str] = {
    "add floating-point numbers": ADD,
    "subtract floating-point numbers": SUBTRACT,
    "multiply floating-point numbers": MULTIPLY,
    FLOAT_DIVIDE: QUOTIENT,
}
NEGATE_FLOAT: str = "negate a floating-point number"
ROUND_FLOAT: str = "round a floating-point number"
ZERO: str = "zero"
KEEPS_SIGN: str = "keeps its sign"
AS_FLOAT: str = "number as floating point"
RULE: str = "rule"
ON_ZERO: str = "on_zero"
ERROR: str = "error"
ERROR_EVEN_FOR_NULL: str = "error even for NULL"
ZERO_EVEN_FOR_NULL: str = "zero even for NULL"
ERROR_UNLESS_NAN: str = "error unless NaN"
INFINITY_OR_ZERO: str = "infinity or zero"
ERROR_OR_ZERO: str = "error or zero"
DIGITS_THEN_DIVIDE: str = "digits, then divide"
ROUNDING: str = "rounding"
STEPS: str = "steps"
EXACT_STEPS: str = "exact"
PAST: str = "past"
WRAPS: str = "wraps"
MULTIPLE_BELOW: str = "multiple below"
DEFAULTS: dict[str, str] = {STEPS: EXACT_STEPS, PAST: ERROR, NAN: NO_NAN}
SIGNED_128: str = "signed 128-bit"
SETTINGS: dict[str, tuple[str, ...]] = {
    DIVIDE: (ROUNDING, ON_ZERO),
    WHOLE_DIVIDE: (ON_ZERO,),
    REMAINDER: (REST_SIGN, ON_ZERO),
    ADD: (STEPS,),
    SUBTRACT: (STEPS,),
    MULTIPLY: (STEPS,),
    NEGATE: (PAST,),
    ABSOLUTE: (PAST,),
    ABSOLUTE_WHOLE: (),
    ABSOLUTE_FLOAT: (),
    SIGN: (NAN,),
    SIGN_FLOAT: (ZERO,),
    SQUARE_ROOT: (BELOW_ZERO,),
    ROUND: (DIGITS, ROUNDING),
    **dict.fromkeys(EXTREMES, (NULLS,)),
    **dict.fromkeys(FLOAT_EXTREMES, (NULLS, NAN)),
    NEGATE_WHOLE: (PAST,),
    ROUND_WHOLE: (DIGITS, ROUNDING, PAST),
    AS_DECIMAL: (),
    **dict.fromkeys(WHOLE_OPERATIONS, (PAST,)),
    **dict.fromkeys(FLOAT_OPERATIONS, (PAST,)),
    FLOAT_DIVIDE: (ON_ZERO, PAST),
    NEGATE_FLOAT: (),
    ROUND_FLOAT: (ROUNDING, ZERO),
    AS_FLOAT: (RULE,),
}
INTEGER: str = "integer"
UNSCALED: str = "unscaled"
DOUBLE: str = "double"
DIVIDE_BY_ZERO: str = "division by zero"
NEGATIVE_ROOT: str = "square root of a negative number"
NULL_OVER_ZERO: str = "NULL divided by zero"
QUOTIENT_DECIMALS: str = "decimals of a PostgreSQL divide"
MISSED_ZERO: str = "divide by zero that went unnoticed"
WRAPPED: str = "ClickHouse answer that wrapped round"
WRAPPED_PMOD: str = "Databricks pmod that wrapped round"
ROUNDED_DOWN: str = "ClickHouse rounded down on unsigned overflow"
TOO_LARGE: str = "answer too large for its type"
TOO_LARGE_ELSEWHERE: str = "answer too large for the other warehouse"
FLOAT_LIMITS: str = "outside what floating point holds"
LONG_DIGITS: str = "last bit of a long ClickHouse number"
OVERFLOWS: frozenset[str] = frozenset({TOO_LARGE, TOO_LARGE_ELSEWHERE})
FEWEST_DECIMALS: int = 16
MOST_DECIMALS: int = 20
MAX_PRECISION: int = 38
DIGITS_HELD: dict[str, int] = {"snowflake": 38, "databricks": 38, "duckdb": 38}
BIGINT_LIMIT: Fraction = Fraction(2**63)
BIGNUMERIC_LIMIT: Fraction = Fraction(2**255, 10**38)
LARGEST_GAP: Fraction = Fraction(5, 10**17)
OUT_OF_RANGE: str = "out of range"

EXACT: str = "exact"
KNOWN_DIFFERENCE: str = "known_difference"
OVERFLOW_DIFFERS: str = "overflow_differs"
BOTH_DIFFER: str = "known_difference_and_overflow_differs"
REFUSED: str = "refused"
NOT_TESTED: str = "not_tested"
WRONG: str = "wrong"
READ: str = "read"
NOT_READ: str = "not_read"
OUTCOMES: tuple[str, ...] = (
    EXACT,
    KNOWN_DIFFERENCE,
    OVERFLOW_DIFFERS,
    BOTH_DIFFER,
    REFUSED,
    NOT_READ,
    NOT_TESTED,
    WRONG,
)
REFUSALS: tuple[str, ...] = ("Unsupported", "UnsupportedTypes")
BESIDE_ROUNDED: tuple[str, ...] = ("1", "-2.5", "NaN")
