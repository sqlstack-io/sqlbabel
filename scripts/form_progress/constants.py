"""Where requirements and answers live, and the words progress is shown in."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_requirements.constants import ADD, MULTIPLY

WAREHOUSES: tuple[str, ...] = (
    "snowflake",
    "databricks",
    "bigquery",
    "postgres",
    "clickhouse",
    "duckdb",
)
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
DIVIDE: str = "exact divide"
SUBTRACT: str = "subtract"
NEGATE: str = "negate"
SAME_VALUE: str = "same value"
NEGATE_WHOLE: str = "negate a whole number"
AS_DECIMAL: str = "whole number as a decimal"
HIDES: str = "hides"
MAY_HIDE: str = "divide by zero that may go unnoticed"
WHOLE_OPERATIONS: dict[str, str] = {
    "add whole numbers": ADD,
    "subtract whole numbers": SUBTRACT,
    "multiply whole numbers": MULTIPLY,
}
ROUNDING: str = "rounding"
STEPS: str = "steps"
EXACT_STEPS: str = "exact"
PAST: str = "past"
WRAPS: str = "wraps"
DEFAULTS: dict[str, str] = {STEPS: EXACT_STEPS, PAST: "error"}
SIGNED_128: str = "signed 128-bit"
SETTINGS: dict[str, tuple[str, ...]] = {
    DIVIDE: (ROUNDING, "on_zero"),
    ADD: (STEPS,),
    SUBTRACT: (STEPS,),
    MULTIPLY: (STEPS,),
    NEGATE: (),
    NEGATE_WHOLE: (PAST,),
    AS_DECIMAL: (),
    **dict.fromkeys(WHOLE_OPERATIONS, (PAST,)),
}
INTEGER: str = "integer"
UNSCALED: str = "unscaled"
DIVIDE_BY_ZERO: str = "division by zero"
NULL_OVER_ZERO: str = "NULL divided by zero"
QUOTIENT_DECIMALS: str = "decimals of a PostgreSQL divide"
WRAPPED: str = "ClickHouse answer that wrapped round"
TOO_LARGE: str = "answer too large for its type"
TOO_LARGE_ELSEWHERE: str = "answer too large for the other warehouse"
OVERFLOWS: frozenset[str] = frozenset({TOO_LARGE, TOO_LARGE_ELSEWHERE})
FEWEST_DECIMALS: int = 16
MOST_DECIMALS: int = 20
MAX_PRECISION: int = 38
DIGITS_HELD: dict[str, int] = {"snowflake": 38, "databricks": 38, "duckdb": 38}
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
