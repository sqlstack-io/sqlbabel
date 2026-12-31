"""The required values that do not depend on a type's size."""

from __future__ import annotations

from scripts.form_requirements.models import Extreme

NULL: Extreme = Extreme("NULL", None)
SIGNS: tuple[tuple[str, int, int], ...] = (
    ("both positive", 1, 1),
    ("negative dividend", -1, 1),
    ("negative divisor", 1, -1),
    ("both negative", -1, -1),
)

TYPE_EXTREMES: dict[str, tuple[Extreme, ...]] = {
    "boolean": (NULL, Extreme("true", "true"), Extreme("false", "false")),
    "text": (
        NULL,
        Extreme("empty", ""),
        Extreme("one space", " "),
        Extreme("spaces at both ends", "  a b  "),
        Extreme("mixed case", "aBc"),
        Extreme("both quotes", "a'b\"c"),
        Extreme("backslash", "a\\nb"),
        Extreme("line break and tab", "a\nb\tc"),
        Extreme("pattern signs", "50%_[a]*.?"),
        Extreme("accent as one character", "é"),
        Extreme("accent as two characters", "é"),
        Extreme("letter whose capital is longer", "straße"),
        Extreme("character outside the basic plane", "\U0001f600"),
        Extreme("a number", "0012"),
        Extreme("long", "ab" * 5_000),
    ),
    "date": (
        NULL,
        Extreme("day before 1970", "1969-12-31"),
        Extreme("first day of 1970", "1970-01-01"),
        Extreme("leap day", "2024-02-29"),
        Extreme("leap day in a century year", "2000-02-29"),
        Extreme("day before March in a century year without one", "1900-02-28"),
        Extreme("last day of a year", "2023-12-31"),
        Extreme("first day of a year in the last ISO week of the one before", "2023-01-01"),
        Extreme("last days of a year in ISO week 1 of the next", "2024-12-30"),
        Extreme("ISO week 53", "2020-12-31"),
        Extreme("Sunday", "2024-03-03"),
        Extreme("Monday", "2024-03-04"),
        Extreme("last day of a 31-day month", "2024-01-31"),
        Extreme("earliest", "0001-01-01"),
        Extreme("latest", "9999-12-31"),
    ),
    "timestamp": (
        NULL,
        Extreme("just before 1970", "1969-12-31 23:59:59.999999"),
        Extreme("start of 1970", "1970-01-01 00:00:00"),
        Extreme("midnight", "2024-02-29 00:00:00"),
        Extreme("last microsecond of a leap day", "2024-02-29 23:59:59.999999"),
        Extreme("last microsecond of a year", "2023-12-31 23:59:59.999999"),
        Extreme("skipped by New York's clocks", "2024-03-10 02:30:00"),
        Extreme("repeated by New York's clocks", "2024-11-03 01:30:00"),
        Extreme("earliest", "0001-01-01 00:00:00"),
        Extreme("latest", "9999-12-31 23:59:59.999999"),
    ),
}

FLOAT_VALUES: tuple[str, ...] = ("0", "-0.0", "1", "3", "0.1", "-1.5", "inf", "-inf", "nan")
DIGITS_OF: dict[int, int] = {32: 24, 64: 53}
LARGEST_POWER: dict[int, int] = {32: 127, 64: 1023}
SMALLEST_POWER: dict[int, int] = {32: -149, 64: -1074}
EXTENDED_DIGITS: int = 64
FIRST_PRECISION: int = 100
MOST_EXACT_BITS: int = 5_000
FAR_PAST: int = 800
NEAREST: str = "nearest"
LONG_DIGITS_THEN_DIVIDE: str = "digits to 64 bits, then divide"
HALFWAY_SPREAD: int = 17
HALFWAY_SEED: int = 0x9E3779B97F4A7C15

GROUP: int = 10_000
GROUP_DIGITS: int = 4
SIGNIFICANT_DIGITS: int = 16
MOST_DECIMALS: int = 1_000
BY_VALUE_DECIMALS: range = range(80)
NEAR_ZERO_STEPS: int = 9
INNER_ROUNDING_STEPS: int = 40
INNER_ROUNDING_PAIRS: int = 3

SIGNED_128_LIMIT: int = 2**127
STORAGE_BITS: dict[int, int] = {9: 32, 18: 64, 38: 128, 76: 256}
ADD: str = "add"
SUBTRACT: str = "subtract"
MULTIPLY: str = "multiply"
QUOTIENT: str = "divide"
POWER: str = "power"
HALF_AWAY_FROM_ZERO: str = "half away from zero"
HALF_TO_EVEN: str = "half to even"
TOWARD_ZERO: str = "toward zero"
DOWN: str = "down"
UP: str = "up"
HALVES_TESTED: int = 8
LONG_SIDE: str = "long side of a right triangle"
LOG_OF_ONE_PLUS: str = "logarithm of 1 plus a number"
SECANT: str = "secant"
COSECANT: str = "cosecant"
ERROR_FUNCTION: str = "error function"
ERROR_REST: str = "1 less the error function"
GAMMA: str = "gamma"
LOG_GAMMA: str = "logarithm of gamma"
FAR_FROM_ZERO: int = 30
FAR_PAST_GAMMA: int = 200
HALF: float = 0.5
GAMMA_IS_ONE: tuple[float, ...] = (1.0, 2.0)
LARGEST_ANGLE_DIGITS: int = 340
