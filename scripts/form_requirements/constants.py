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
STORED_AS: dict[int, tuple[str, str]] = {32: ("<f", "<I"), 64: ("<d", "<Q")}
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
SIGNIFICANT_ROOT_DIGITS: int = 15
SIGNIFICANT_POWER_DIGITS: int = 16
POWER_GROUPS: int = 4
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
PRODUCTS_TESTED: tuple[int, ...] = (0, 1, 2, 3, 28, 65, 100, 111, 267, 1999, 10_007, 123_456_789)
TENS_EACH: int = 5
TENS_TRIED: int = 20
EVEN_TENS_TRIED: int = 400
EVEN_TENS_LARGER: int = 16
LARGE_TENS: tuple[str, ...] = (
    "5e-324",
    "0.0001",
    "1e+22",
    "1e+23",
    "1e+25",
    "1e+30",
    "1.7e+38",
    "1e+300",
)
WHOLE_TENS: tuple[int, ...] = (5, 15, 25, 9007199254740995, 9007199254741005)
DECIMALS_TESTED: tuple[str, ...] = ("0.29", "2.3", "4.71", "8.2", "180.7")
SMALL_STEPS_TESTED: tuple[int, ...] = (5, 6)
LONG_SIDE: str = "long side of a right triangle"
LOG_OF_ONE_PLUS: str = "logarithm of 1 plus a number"
SECANT: str = "secant"
COSECANT: str = "cosecant"
ERROR_FUNCTION: str = "error function"
ERROR_REST: str = "1 less the error function"
GAMMA: str = "gamma"
LOG_GAMMA: str = "logarithm of gamma"
POWER_OF_TWO: str = "2 to the power of a number"
TWO: float = 2.0
FAR_FROM_ZERO: int = 30
FAR_PAST_GAMMA: int = 200
HALF: float = 0.5
GAMMA_IS_ONE: tuple[float, ...] = (1.0, 2.0)
LARGEST_ANGLE_DIGITS: int = 340
NULL_ELEMENT: str = "NULL"
LIST_WORD: str = " list"
SUM_OF_SIZES: str = "sum of the sizes"
ROOT_OF_SQUARES: str = "root of the sum of the squares"
SUM_OF_SQUARES: str = "sum of the squares"
LARGEST_SIZE: str = "largest size"
LISTS: tuple[tuple[str, ...], ...] = (
    (),
    ("NULL",),
    ("3", "NULL", "4"),
    ("NULL", "nan"),
    ("inf", "NULL"),
    ("0",),
    ("-0.0",),
    ("-0.0", "0"),
    ("-5",),
    ("0.1",),
    ("3", "4"),
    ("3", "-4"),
    ("-3", "0", "-4"),
    ("0.1", "0.2", "0.3"),
    ("0.3", "0.2", "0.1"),
    ("nan",),
    ("nan", "-2"),
    ("-2", "nan"),
    ("nan", "nan"),
    ("inf",),
    ("-inf", "1"),
    ("1", "-inf"),
    ("inf", "-inf"),
    ("nan", "-inf"),
    ("-inf", "nan"),
    ("1e200", "1e200"),
    ("1e-200", "1e-200"),
    ("1", "1e-200"),
    ("inf", "1e-200"),
    ("1e200", "inf"),
    ("1.7e308", "-1.7e308"),
    ("1.7e308", "-1.7e308", "nan"),
    ("1.7e308", "1.7e308", "-inf"),
    ("1.7976931348623157e308",),
    ("-1.7976931348623157e308", "1"),
    ("1.3e154", "1.3e154", "1.3e154"),
    ("1.3e154", "1.3e154", "1.3e154", "inf"),
    ("inf", "1.3e154", "1.3e154", "1.3e154"),
    ("1.3e154", "1.3e154", "1.3e154", "nan"),
    ("1.3e154", "1.3e154", "1.3e154", "1e200"),
    ("1e200", "1.3e154", "1.3e154", "1.3e154"),
    ("1.3407807929942596e154",),
    ("1.3407807929942597e154",),
    ("5e-324",),
    ("5e-324", "-5e-324"),
    ("1.5717277847026285e-162",),
    ("1.5717277847026288e-162",),
    ("1.6e-162", "1.6e-162"),
    ("2.2250738585072014e-308", "1e-310"),
    ("1e16", "1", "1"),
    ("1", "1", "1e16"),
    ("1e8", "1", "-1e-8"),
)
PRODUCT_LISTS: tuple[tuple[str, ...], ...] = (
    ("1e200", "1e200", "1e-200"),
    ("1e-200", "1e200", "1e200"),
    ("1e200", "1e-200", "1e200"),
    ("1e-200", "1e-200", "1e200"),
    ("1e200", "1e-200", "1e-200"),
    ("1e200", "1e200", "0"),
    ("0", "1e200", "1e200"),
    ("1e200", "1e200", "-inf"),
    ("1e200", "-1e200", "nan"),
    ("nan", "1e200", "1e200"),
    ("inf", "1e200", "1e200"),
    ("1e-200", "1e-200", "0"),
    ("0", "1e-200", "1e-200"),
    ("1e-200", "1e-200", "inf"),
    ("1e-200", "1e-200", "nan"),
    ("-1e-200", "1e-200"),
    ("-1e-200", "1e-200", "-1"),
    ("-0.0", "1"),
    ("1", "-0.0"),
    ("-0.0", "-0.0"),
    ("0", "-5"),
    ("-2", "0"),
    ("inf", "0"),
    ("0", "-inf"),
    ("5e-324", "0.5"),
    ("5e-324", "0.75"),
    ("5e-324", "1.5"),
    ("0.5", "5e-324", "2"),
    ("1e-310", "1e-5", "1e10"),
    ("1e10", "1e-5", "1e-310"),
    ("1e-310", "0"),
    ("1e-310", "inf"),
    ("1.7976931348623157e308", "1.0000000000000002"),
    ("1.7976931348623157e308", "0.5", "2"),
    ("1.7976931348623157e308", "2", "0.5"),
    ("NULL", "NULL"),
    ("2", "NULL", "4"),
    ("NULL", "-3"),
    ("NULL", "-0.0"),
    ("1e200", "NULL", "1e200"),
    ("1e-200", "NULL", "1e-200", "NULL", "0"),
    ("0.1", "0.7", "1.1", "1.3"),
    ("1.3", "1.1", "0.7", "0.1"),
)
SQUARED_LISTS: tuple[tuple[str, ...], ...] = (
    ("1.1113793747425387e-162",),
    ("1.3407807929942596e154", "1.3407807929942596e154"),
    ("9.480750960033984e+153", "9.480750960033984e+153"),
    ("1e150", "1e-200"),
    ("-1.1", "2.2"),
    ("1.1113793747425387e-162",) * 4,
    ("1.4916681462400413e-154", *("1.1113793747425387e-162",) * 16),
    (*("1.1113793747425387e-162",) * 16, "1.4916681462400413e-154"),
    ("1.4916681462400413e-154", *("1.1113793747425387e-162",) * 64),
    ("1.5717277847026288e-162",) * 17,
    ("0.1",) * 15,
    ("0.1",) * 16,
    ("0.1",) * 17,
    ("0.1",) * 33,
)
LONG_LISTS: tuple[tuple[str, str, int], ...] = (
    ("0.1", "0.1", 200),
    ("1", "1.1102230246251565e-16", 200),
    ("1", "1.0536712127723509e-08", 200),
)
EXACT_NUMBER: str = "the exact number"
SHORTEST_TEXT: str = "the shortest text"
ANY_TEXT: str = "a text of the number"
PRODUCT_RULE: str = "the product"
NEAREST_PRODUCT: str = "the nearest product"
DIGITS_BESIDE_HALVES: tuple[int, ...] = (3, 8, 15, 16, 17)
HALVES_EACH: int = 12
SPREAD: int = 7_368_787
HALVES_ALWAYS: dict[int, tuple[int, ...]] = {32: (115,), 64: ()}
EVEN_HALVES: tuple[int, ...] = (15, 25, 45, 75, 2675)
CUTS_ALWAYS: tuple[str, ...] = (
    "0.29",
    "0.9999999999999999",
    "1.11805",
    "1.1400000000000001",
    "2.3",
    "4194303.9999999995",
    "5e-324",
    "1.7976931348623157e+308",
)
PROMOTED_QUOTIENTS: tuple[tuple[str | None, str | None], ...] = (
    ("9007199254740995", "3"),
    ("-9007199254740995", "3"),
    ("9007199254740993", "1"),
    ("9007199254740995", "-1"),
    ("9223372036854775805", "4"),
    ("-9223372036854775805", "4"),
    ("9223372036854774784", "1"),
    ("9223372036854775295", "1"),
    ("9223372036854775296", "1"),
    ("-9223372036854774784", "1"),
    ("7", "2"),
    ("-7", "2"),
    ("7", "-2"),
    ("-7", "-2"),
    ("2147483647", "3"),
    ("-2147483648", "3"),
    (None, "0"),
    ("9223372036854775807", None),
    ("9223372036854775807", "0"),
)
MOST_FLOAT_DIGITS: int = 400
TEXT_DECIMAL_LIMIT: int = 10**15
EDGE_TIMES: tuple[int, ...] = (1, 7, 123, 98765, 1234567891, 12345678912345, 100000000000029)
BESIDE_TEXT_DECIMALS: tuple[str, ...] = (
    "5e-16",
    "0.9999999999999999",
    "20300679650689.0625",
    "169039182716900.625",
    "562949953421312.125",
    "562949953421312.375",
    "562949953421312.625",
    "562949953421312.875",
    "999999999999999.9",
    "1e15",
)
BESIDE_SINGLE_DECIMALS: tuple[str, ...] = (
    "1e-45",
    "5e-8",
    "0.00390625",
    "6.2",
    "32767.99609375",
    "9999999",
    "1e7",
    "922337148928",
    "3.4028234663852886e38",
)
TEXT_DECIMALS: dict[int, tuple[tuple[str, ...], int]] = {
    32: (BESIDE_SINGLE_DECIMALS, 10**7),
    64: (BESIDE_TEXT_DECIMALS, TEXT_DECIMAL_LIMIT),
}
