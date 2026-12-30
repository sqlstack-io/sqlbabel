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
    "float": (
        NULL,
        Extreme("zero", "0"),
        Extreme("negative zero", "-0.0"),
        Extreme("a fraction binary cannot hold", "0.1"),
        Extreme("negative", "-1.5"),
        Extreme("largest", "1.7976931348623157e308"),
        Extreme("most negative", "-1.7976931348623157e308"),
        Extreme("smallest above zero", "5e-324"),
        Extreme("first whole number with a gap after it", "9007199254740992"),
        Extreme("infinity", "Infinity"),
        Extreme("negative infinity", "-Infinity"),
        Extreme("not a number", "NaN"),
    ),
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

GROUP: int = 10_000
GROUP_DIGITS: int = 4
SIGNIFICANT_DIGITS: int = 16
MOST_DECIMALS: int = 1_000
BY_VALUE_DECIMALS: range = range(80)
NEAR_ZERO_STEPS: int = 9
INNER_ROUNDING_STEPS: int = 40
INNER_ROUNDING_PAIRS: int = 3

SIGNED_128_LIMIT: int = 2**127
ADD: str = "add"
MULTIPLY: str = "multiply"
HALF_AWAY_FROM_ZERO: str = "half away from zero"
HALF_TO_EVEN: str = "half to even"
TOWARD_ZERO: str = "toward zero"
