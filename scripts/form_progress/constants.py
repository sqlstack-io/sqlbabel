"""Where requirements and answers live, and the words progress is shown in."""

from __future__ import annotations

from fractions import Fraction
from itertools import product
from typing import Any

from scripts.form_requirements.constants import (
    ADD,
    EXACT_NUMBER,
    MULTIPLY,
    NEAREST_PRODUCT,
    QUOTIENT,
    SHORTEST_TEXT,
    SUBTRACT,
)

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
POSTGRES: str = "postgres"
CLICKHOUSE: str = "clickhouse"
DUCKDB: str = "duckdb"
WHOLE_COLUMN_BITS: dict[str, tuple[int, ...]] = {
    DATABRICKS: (8, 16, 32, 64),
    BIGQUERY: (64,),
    "postgres": (16, 32, 64),
}
COLUMN_NAMES: tuple[str, ...] = ("a", "b")
QUOTED: str = r"""'(?:[^']|'')*'|"(?:[^"]|"")*\""""
BARE_FIELD: str = r"(?<![\w).])[A-Za-z_]\w*\.[A-Za-z_]"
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
FLOATS: str = "floats"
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
IS_NAN: str = "is not a number"
IS_INFINITE: str = "is infinite"
IS_FINITE: str = "is finite"
FLOAT_CHECKS: tuple[str, ...] = (IS_NAN, IS_INFINITE, IS_FINITE)
TRUTH_AS_NUMBER: str = "true or false as a number"
CHECKED_NULL: str = "null"
FALSE: str = "false"
TRUTH: str = "true or false"
TRUTHS: dict[str, str] = {"true": "1", FALSE: "0"}
REPLACE_FLOAT: str = "replace a floating-point number"
REPLACES: str = "replaces"
WORKED_OUT: str = "worked_out"
ALWAYS: str = "always"
SQUARE_ROOT: str = "square root"
BELOW_ZERO: str = "below_zero"
DECIMAL_ROOT: str = "square root of a decimal"
KEEPS: str = "keeps"
DECIMAL_POWER: str = "whole power of a decimal"
EXPONENT: str = "exponent"
SURE_POWER_DIGITS: int = 16
NINE_DECIMALS: str = "9"
NINE_IN_BINARY: str = "9, in binary"
MOST_SURE_WHOLE: int = 8
ROOT_DECIMALS: int = 9
BINARY_ROOT_DIGITS: int = 94
MOST_ROOT_GROUPS: int = 9
HARD_ROOTS: tuple[str, ...] = (
    "609507855.732797730",
    "609507855.732797729",
    "722062082.213264297",
    "8928496229728091748583.44",
    "902054523573392031241428",
    "90000000000000000000000300000.000000001",
    "90000000000000000000000300000",
    "0.000000001",
    "2",
    "3",
)
NULL_BELOW_ZERO: str = "NULL"
WHOLE_ROOTS: tuple[float, ...] = (4.0, 2.0, 0.25)
SQUARE_REMAINDERS: range = range(-31, 34, 8)
POWER: str = "power"
ZERO_TO_NEGATIVE: str = "zero_to_negative"
ZERO_TO_MINUS_INFINITY: str = "zero_to_minus_infinity"
NEGATIVE_TO_FRACTION: str = "negative_to_fraction"
MINUS_INFINITY_TO_FRACTION: str = "minus_infinity_to_fraction"
NEGATIVE_TO_NAN: str = "negative_to_nan"
ONE: str = "one"
NAN_WORD: str = "NaN"
MAX_ULPS: str = "measured_max_ulps"
LONG_SIDE: str = "long side of a right triangle"
LOG_OF_ONE_PLUS: str = "logarithm of 1 plus a number"
SECANT: str = "secant"
COSECANT: str = "cosecant"
MINUS_ONE_AND_BELOW: str = "minus_one_and_below"
AT_ZERO: str = "at_zero"
AT_POLE: str = "at_pole"
ERROR_FUNCTION: str = "error function"
ERROR_REST: str = "1 less the error function"
GAMMA: str = "gamma"
LOG_GAMMA: str = "logarithm of gamma"
POWER_OF_TWO: str = "2 to the power of a number"
MATHS_LIMITS: dict[str, dict[str, int]] = {
    LONG_SIDE: {
        "snowflake": 2,
        "databricks": 2,
        "bigquery": 2,
        "postgres": 1,
        "clickhouse": 1,
        "duckdb": 2,
    },
    LOG_OF_ONE_PLUS: {
        "snowflake": 2,
        "databricks": 1,
        "bigquery": 2,
        "postgres": 2,
        "clickhouse": 1,
        "duckdb": 2,
    },
    SECANT: dict.fromkeys(
        ("snowflake", "databricks", "bigquery", "postgres", "clickhouse", "duckdb"), 2
    ),
    COSECANT: dict.fromkeys(
        ("snowflake", "databricks", "bigquery", "postgres", "clickhouse", "duckdb"), 2
    ),
    ERROR_FUNCTION: {"postgres": 1, "clickhouse": 1},
    ERROR_REST: {"postgres": 3, "clickhouse": 3},
    GAMMA: {"postgres": 9, "clickhouse": 6, "duckdb": 6},
    LOG_GAMMA: {"postgres": 3, "clickhouse": 3, "duckdb": 3},
    POWER_OF_TWO: dict.fromkeys(
        ("snowflake", "databricks", "bigquery", "postgres", "clickhouse", "duckdb"), 1
    ),
}
LOG_GAMMA_GAP: float = 3e-13
MAX_ULPS_NEAR_ONE: str = "measured_max_ulps_near_one"
NEAR_ONE: float = 0.0625
POWER_LIMITS: dict[str, tuple[int, int]] = {
    "snowflake": (1, 1),
    "databricks": (1, 1),
    "bigquery": (1, 1),
    "postgres": (1, 1),
    "clickhouse": (2, 89),
    "duckdb": (1, 1),
}
HARD_NUMBERS: dict[str, tuple[tuple[str, ...], ...]] = {
    LONG_SIDE: (
        ("3", "4"),
        ("-3", "4"),
        ("0", "0"),
        ("-0.0", "-0.0"),
        ("0", "-5"),
        ("-5", "0"),
        ("0", "nan"),
        ("nan", "0"),
        ("inf", "nan"),
        ("nan", "inf"),
        ("-inf", "nan"),
        ("nan", "-inf"),
        ("inf", "-inf"),
        ("1", "-inf"),
        ("1e200", "1e200"),
        ("1e-200", "1e-200"),
        ("1e-200", "-1e-190"),
        ("1.7976931348623157e308", "1e292"),
        ("1.7976931348623157e308", "1.7976931348623157e308"),
        ("1.7976931348623157e308", "1.8e300"),
        ("1.8e300", "1.7976931348623157e308"),
        ("1.7976931348623157e308", "1.9e300"),
        ("1.9e300", "1.7976931348623157e308"),
        ("1.7976931348623157e308", "2e300"),
        ("2e300", "1.7976931348623157e308"),
        ("1.7976931348623157e308", "3e300"),
        ("3e300", "1.7976931348623157e308"),
        ("1.7976931348623157e308", "4e300"),
        ("4e300", "1.7976931348623157e308"),
        ("1.7976931348623157e308", "6e300"),
        ("6e300", "1.7976931348623157e308"),
        ("1.7976931348623155e308", "2e300"),
        ("2e300", "1.7976931348623155e308"),
        ("1.7976931348623155e308", "3.5e300"),
        ("3.5e300", "1.7976931348623155e308"),
        ("1.7976931348623155e308", "6e300"),
        ("6e300", "1.7976931348623155e308"),
        ("-1.7976931348623157e308", "2e300"),
        ("2e300", "-1.7976931348623157e308"),
        ("1.3e308", "1.3e308"),
        ("1.2e308", "1.2e308"),
        ("5e-324", "5e-324"),
        ("5e-324", "1e-323"),
        ("5e-324", "1"),
        ("2.2250738585072014e-308", "1e-310"),
        ("248.54146812003725", "26.740566130524524"),
        ("1.0380739536170932e+117", "-5.772758470425386e+118"),
        ("0.08547523655079685", "-0.35567249291755737"),
        ("-2.4577965651932354", "5.995219760733808"),
        ("-6.842093121435095e+302", "1.0970253725309074e+302"),
        ("1", "1e-8"),
        ("1", "2.1073424255447e-08"),
    ),
    LOG_OF_ONE_PLUS: (
        ("0",),
        ("-0.0",),
        ("1",),
        ("-1",),
        ("-2",),
        ("1e-20",),
        ("-1e-20",),
        ("5e-324",),
        ("-5e-324",),
        ("-0.9999999999999999",),
        ("-0.9999999999980623",),
        ("2.220446049250313e-16",),
        ("1.1102230246251565e-16",),
        ("2.9618584518428394e-06",),
        ("3.0075345154801535e-07",),
        ("-4.6130885794880477e-11",),
        ("-0.7578260228265705",),
        ("0.9999999999999999",),
        ("1.0000000000000002",),
        ("1.6391035287088767",),
        ("2.1034868709715415e+265",),
        ("-1.0000000000000002",),
        ("1.7976931348623157e308",),
        ("inf",),
        ("-inf",),
        ("nan",),
    ),
    SECANT: (
        ("1.8745193231428786e+75",),
        ("1.6323983240688975e+275",),
        ("3.157272672070141e+116",),
        ("7.866212243270016e+202",),
        ("1.7942753299789477e+212",),
        ("5.999452148678163e+284",),
        ("6.738046514059517e+73",),
        ("6.123038577885125e+65",),
        ("1.5986289000543612e+74",),
        ("-1.5986289000543612e+74",),
        ("1.7765241907548024e+269",),
        ("0",),
        ("-0.0",),
        ("1",),
        ("-1",),
        ("1.5707963267948966",),
        ("-1.5707963267948966",),
        ("3.141592653589793",),
        ("-3.141592653589793",),
        ("4.71238898038469",),
        ("6.283185307179586",),
        ("1e-20",),
        ("-1e-20",),
        ("5e-324",),
        ("-5e-324",),
        ("1e-310",),
        ("-1e-310",),
        ("2.2250738585072014e-308",),
        ("5.562684646268003e-309",),
        ("5.56268464626801e-309",),
        ("-9.361377060252",),
        ("4.9833540750469645",),
        ("139.8649139950348",),
        ("122.52211349003176",),
        ("183847.0407406623",),
        ("99565043103.25516",),
        ("-359957823496876.7",),
        ("1e22",),
        ("1.1814520423615255e+290",),
        ("-9.76305962627861e+140",),
        ("5.319372648326541e+255",),
        ("1.7976931348623157e308",),
        ("-1.7976931348623157e308",),
        ("inf",),
        ("-inf",),
        ("nan",),
    ),
    COSECANT: (
        ("-2.235426152504689e+211",),
        ("-5.692994544489613e+247",),
        ("3.1713326902164618e+87",),
        ("9024943372291788.0",),
        ("1.024216355181721e+174",),
        ("1.1573361978477008e+276",),
        ("1.601563737896735e+95",),
        ("8.095985741369106e+37",),
        ("2.331386745148063e+283",),
        ("1.2853022199154463e+174",),
        ("-1.2853022199154463e+174",),
        ("1.0638745296653083e+256",),
        ("3.553048381509605e+269",),
        ("1e-12",),
        ("1e-13",),
        ("-1e-17",),
        ("1e-300",),
        ("0",),
        ("-0.0",),
        ("1",),
        ("-1",),
        ("1.5707963267948966",),
        ("-1.5707963267948966",),
        ("3.141592653589793",),
        ("-3.141592653589793",),
        ("4.71238898038469",),
        ("6.283185307179586",),
        ("1e-20",),
        ("-1e-20",),
        ("5e-324",),
        ("-5e-324",),
        ("1e-310",),
        ("-1e-310",),
        ("2.2250738585072014e-308",),
        ("5.562684646268003e-309",),
        ("5.56268464626801e-309",),
        ("-9.361377060252",),
        ("4.9833540750469645",),
        ("139.8649139950348",),
        ("122.52211349003176",),
        ("183847.0407406623",),
        ("99565043103.25516",),
        ("-359957823496876.7",),
        ("1e22",),
        ("1.1814520423615255e+290",),
        ("-9.76305962627861e+140",),
        ("5.319372648326541e+255",),
        ("1.7976931348623157e308",),
        ("-1.7976931348623157e308",),
        ("inf",),
        ("-inf",),
        ("nan",),
    ),
    POWER_OF_TWO: (
        ("0",),
        ("-0.0",),
        ("inf",),
        ("-inf",),
        ("nan",),
        ("1",),
        ("-1",),
        ("0.5",),
        ("-0.5",),
        ("3.3",),
        ("-1.6253363429941814",),
        ("5e-324",),
        ("-5e-324",),
        ("1e-20",),
        ("1023",),
        ("1023.9999999999999",),
        ("1024",),
        ("1024.0000000000002",),
        ("-1022",),
        ("-1024.717735564456",),
        ("-1025.5158294320433",),
        ("-1074",),
        ("-1074.9999999999998",),
        ("-1075",),
        ("-1075.0000000000002",),
        ("1.7976931348623157e308",),
        ("-1.7976931348623157e308",),
    ),
    ERROR_FUNCTION: (
        ("0",),
        ("-0.0",),
        ("inf",),
        ("-inf",),
        ("nan",),
        ("1",),
        ("-1",),
        ("2",),
        ("-2",),
        ("5e-324",),
        ("-5e-324",),
        ("1.7976931348623157e308",),
        ("-1.7976931348623157e308",),
        ("0.5",),
        ("-0.5",),
        ("1e-310",),
        ("-1e-310",),
        ("1e-20",),
        ("6",),
        ("-6",),
        ("27.3",),
        ("-27.3",),
        ("0.8436834997583431",),
        ("0.08972076363420811",),
        ("-0.8437499999996981",),
        ("1.25",),
        ("0.84375",),
        ("4.5883065368266575e-287",),
    ),
    ERROR_REST: (
        ("0",),
        ("-0.0",),
        ("inf",),
        ("-inf",),
        ("nan",),
        ("1",),
        ("-1",),
        ("2",),
        ("-2",),
        ("5e-324",),
        ("-5e-324",),
        ("1.7976931348623157e308",),
        ("-1.7976931348623157e308",),
        ("0.5",),
        ("-0.5",),
        ("1e-310",),
        ("-1e-20",),
        ("6",),
        ("-6",),
        ("26.5",),
        ("26.6",),
        ("27.2",),
        ("27.3",),
        ("-27.3",),
        ("1.2499999999999167",),
        ("1.2090772073226734",),
        ("19.020946255657478",),
        ("0.8437499999999846",),
        ("26.53828337573466",),
        ("1.25",),
        ("-1.25",),
    ),
    GAMMA: (
        ("0",),
        ("-0.0",),
        ("inf",),
        ("-inf",),
        ("nan",),
        ("1",),
        ("-1",),
        ("2",),
        ("-2",),
        ("5e-324",),
        ("-5e-324",),
        ("1.7976931348623157e308",),
        ("-1.7976931348623157e308",),
        ("3",),
        ("7",),
        ("23",),
        ("24",),
        ("29",),
        ("98",),
        ("170",),
        ("171",),
        ("171.6",),
        ("171.7",),
        ("-3",),
        ("-170",),
        ("0.5",),
        ("-0.5",),
        ("-1.5",),
        ("1e-310",),
        ("-1e-310",),
        ("1e-300",),
        ("-170.5",),
        ("-177.5",),
        ("-178.9",),
        ("-179.5",),
        ("-184.5",),
        ("1e18",),
        ("-1e18",),
        ("-5.996647606750431",),
        ("-92.99965751344509",),
        ("-125.99257513819519",),
        ("6.00045976473991",),
        ("4.722733039249287",),
        ("10.456460721313366",),
        ("65.6639683726805",),
        ("126.09751430081008",),
        ("-19.921796919806432",),
        ("-6.99999999980772",),
        ("-3.0000000000000004",),
        ("-2.9999999999999996",),
    ),
    LOG_GAMMA: (
        ("0",),
        ("-0.0",),
        ("inf",),
        ("-inf",),
        ("nan",),
        ("1",),
        ("-1",),
        ("2",),
        ("-2",),
        ("5e-324",),
        ("-5e-324",),
        ("1.7976931348623157e308",),
        ("-1.7976931348623157e308",),
        ("3",),
        ("0.5",),
        ("-0.5",),
        ("1e-310",),
        ("-1e-310",),
        ("1e300",),
        ("1e306",),
        ("171.7",),
        ("0.9999999999999999",),
        ("1.0000000000000002",),
        ("2.0000000000000004",),
        ("11.000229557964703",),
        ("11.000000001428607",),
        ("130.00158284444245",),
        ("10.246636095038944",),
        ("0.7159831980894003",),
        ("65.22696537230344",),
        ("489594244904213.7",),
        ("9.514270080549084e-08",),
        ("-1.5",),
        ("-126.00000000000001",),
        ("-15.000000000000002",),
        ("-114762137.00000001",),
        ("-2.4570247382208006",),
        ("-2.747682646727413",),
        ("-17.999999999999762",),
        ("-177.22832088387145",),
        ("-1e-20",),
        ("-1e-21",),
        ("-1e-10",),
        ("-3.0000000000000004",),
        ("-7402.759263725369",),
        ("-734.9999999999998",),
    ),
}
POLE_WAREHOUSES: tuple[str, ...] = (SNOWFLAKE, DATABRICKS, "duckdb")
POLE_LIMITS: tuple[tuple[float, int], ...] = (
    (1e17, 150_000),
    (1e16, 42_000),
    (1e15, 7_500),
    (1e14, 800),
    (1e13, 60),
    (1e12, 10),
)
SPECIAL_BASES: tuple[str, ...] = (
    *("0", "-0.0", "1", "-1", "2", "-2", "0.5", "-0.5", "inf", "-inf", "nan"),
)
SPECIAL_EXPONENTS: tuple[str, ...] = (
    *("0", "1", "2", "3", "-1", "-2", "-3", "0.5", "-0.5", "-1.5", "5e-324", "inf", "-inf", "nan"),
)
HARD_POWERS: tuple[tuple[str, str], ...] = (
    ("0.9996821811494964", "-2165338.7779068914"),
    ("0.9999999594421511", "16372565217.0"),
    ("0.9989824197276285", "-669926.1766618933"),
    ("-0.999999999", "-500000000000.0"),
    ("0.9990593153142071", "97351.07851866123"),
    ("0.9891845718861921", "63043.0"),
    ("1.0860322287712754", "8079.0"),
    ("1.0625", "10722.5"),
    ("-1.0625", "10723.0"),
    ("1.0625000000000002", "10722.5"),
    ("-1.0625000000000002", "10723.0"),
    ("1.0624999999999998", "10722.5"),
    ("-1.0624999999999998", "10723.0"),
    ("0.9375", "-10072.5"),
    ("-0.9375", "-10071.0"),
    ("0.9375000000000001", "-10072.5"),
    ("-0.9375000000000001", "-10071.0"),
    ("0.9374999999999999", "-10072.5"),
    ("-0.9374999999999999", "-10071.0"),
    ("217673", "3"),
    ("-245801", "3"),
    ("21322", "4"),
    ("1555", "5"),
    ("253967", "3"),
    ("106135561", "2"),
    ("2.3760825449740825e+294", "-0.907681487126695"),
    ("6.435006721396087e+201", "-0.05904379076173677"),
    ("2", "-0.5"),
    ("33.47", "38"),
    ("805.39", "0.25"),
    ("4503599627370497", "0.5"),
    ("2", "1023"),
    ("2", "-1074"),
    ("2", "-1075"),
    ("-2", "-1074"),
    ("2", "1024"),
    ("-2", "1025"),
    ("3", "-700"),
    ("1e200", "2"),
    ("1e-200", "2"),
    ("-1e-200", "3"),
)
GREATEST: str = "greatest"
LEAST: str = "least"
GREATEST_FLOAT: str = "greatest floating-point number"
LEAST_FLOAT: str = "least floating-point number"
EXTREMES: tuple[str, ...] = (GREATEST, LEAST)
FLOAT_EXTREMES: tuple[str, ...] = (GREATEST_FLOAT, LEAST_FLOAT)
NULLS: str = "nulls"
SKIPPED: str = "skipped"
WINS: str = "wins"
GIVES_FIRST: str = "gives the first side"
NAN: str = "nan"
NO_NAN: str = "none"
ROUND: str = "round"
DIGITS: str = "digits"
ROUND_QUOTIENT: str = "round a PostgreSQL divide"
SAME_VALUE: str = "same value"
COUNT_BITS: str = "count of the 1 bits"
WHOLE_POWER: str = "whole power that stops at the largest number"
WHOLE_DIGITS: str = "digits of a whole number"
BASE: str = "base"
BINARY: int = 2
HEX: int = 16
LETTERS: str = "letters"
CAPITAL: str = "capital"
WHOLE_GROUPS_OF: str = "whole_groups_of"
DIGITS_BELOW_ZERO: str = "below_zero"
MINUS_SIGN: str = "minus sign"
BITS: str = "bits"
DIGITS_AND_LETTERS: str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"
REPLACE_WHOLE: str = "replace a whole number"
REPLACED: str = "replaced"
WITH: str = "with"
TEXT: str = "text"
COUNTED: str = "counted"
BUCKET: str = "bucket from a list of bounds"
BUCKET_FLOAT: str = "bucket of a floating-point number from a list of bounds"
LAST_BUCKET: str = "the last bucket"
BOUNDS: str = "bounds"
COMMON_DIVISOR: str = "greatest common divisor"
COMMON_MULTIPLE: str = "lowest common multiple"
COMMON: tuple[str, ...] = (COMMON_DIVISOR, COMMON_MULTIPLE)
FAILS: str = "fails"
NEVER: str = "never"
ZERO_AND_LIMITS: str = "on zero and the type's limits"
SMALLEST_OVER_MINUS_ONE: str = "on the smallest number over -1"
NULL_ON_SMALLEST: str = "NULL on the smallest number over -1"
ON_SMALLEST: tuple[str, ...] = (SMALLEST_OVER_MINUS_ONE, NULL_ON_SMALLEST)
WHOLE_BITS: tuple[int, ...] = (8, 16, 32, 64, 128)
FEWEST_LIMITED_BITS: int = 64
CAST_WHOLE: str = "cast to a whole number"
CAST_DECIMAL: str = "cast to a decimal"
CASTS: tuple[str, ...] = (CAST_WHOLE, CAST_DECIMAL)
CAST_FLOAT: str = "cast a floating-point number to a decimal"
LIST_LENGTH: str = "length of a list as a vector"
LIST_PRODUCT: str = "product of a list in order"
LIST_ANSWERS: tuple[str, ...] = (LIST_LENGTH, LIST_PRODUCT)
LENGTH_OF: str = "of"
EMPTY_PRODUCT: str = "empty"
EMPTY_IS_ZERO: str = "0"
LIST_NULLS: str = "list_nulls"
NULL_IN_LIST: str = "NULL in a list"
SEEDED: str = "random number from a seed"
SEEDED_FUNCTION: str = "function"
NORMAL_NUMBERS: str = "databricks randn"
WHOLE_NUMBERS: str = "snowflake random"
SEEDED_CALLS: dict[str, str] = {
    "databricks rand": "rand",
    "databricks random": "random",
    NORMAL_NUMBERS: "randn",
    WHOLE_NUMBERS: "RANDOM",
}
NEGATE_WHOLE: str = "negate a whole number"
ROUND_WHOLE: str = "round a whole number"
AS_DECIMAL: str = "whole number as a decimal"
HIDES: str = "hides"
BESIDE_ZERO: str = "beside zero or NULL"
BESIDE_NULL: str = "beside NULL"
BESIDE_NULL_NOT_ZERO: str = "beside NULL, not beside zero"
MAY_HIDE: str = "failure that may go unnoticed"
MAY_LOSE_SIGN: str = "zero that may lose its sign"
ANY_OTHER: str = "any other warehouse"
PLUS: str = "plus"
MINUS: str = "minus"
BOTH_ZEROS: frozenset[str] = frozenset({PLUS, MINUS})
MINUS_ZEROS: frozenset[str] = frozenset({"-0", "-0.0", "-0.0e0"})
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
FLOAT_REMAINDER: str = "remainder of floating-point numbers"
FLOAT_DIVIDES: tuple[str, ...] = (FLOAT_DIVIDE, FLOAT_REMAINDER)
EXACT_RULE: str = "exact"
EXACT_PLUS_DIVISOR: str = "exact, plus the divisor below zero"
DIVIDED_PLUS_SIZE: str = "divided, plus the divisor's size below zero"
DIVISOR_EXPONENT: str = "divisor_exponent"
HARD_REMAINDERS: tuple[tuple[float, float], ...] = (
    (1e17, 11.0),
    (1e17, 169.0),
    (1.0, 0.1),
    (0.3, 0.1),
    (5.5, -2.0),
    (6.0, 2.0),
    (1e300, 3.0),
    (1e300, 1e-300),
    (1.7976931348623157e308, 835.9293388159498),
    (1.0, 5e-324),
    (5e-324, 2.0),
    (9007199254740993.0, 2.0),
)
LOWEST_FLOAT: str = "-1.7976931348623157e+308"
NEXT_LOWEST_FLOAT: str = "-1.7976931348623155e+308"
MOVED_REMAINDERS: tuple[tuple[str | None, str | None], ...] = (
    *((left, LOWEST_FLOAT) for left in ("-1", "-5e-324", "-1e308", LOWEST_FLOAT, "1")),
    *((left, LOWEST_FLOAT) for left in ("0", "-0.0", None, "nan", "-inf")),
    *((left, NEXT_LOWEST_FLOAT) for left in ("-1", "-5e-324", LOWEST_FLOAT)),
    ("1e308", "1e-300"),
    ("-1e308", "1e-300"),
    ("-5", "3"),
    ("-5", "-3"),
    ("-6", "3"),
    ("-6", "-3"),
    ("-1", "-1e308"),
    ("-1e308", "-1.7e308"),
    *((left, "0") for left in ("nan", "inf", "-inf", "-1", None)),
    *((left, "-0.0") for left in ("nan", "inf", "-inf", "-1", None)),
)
MIXED_REMAINDERS: tuple[tuple[str, str], ...] = (
    ("77", "0.07"),
    ("-77", "0.07"),
    ("193", "1e-20"),
    ("-193", "1e-20"),
    ("9007199254740993", "2.5"),
    ("-9007199254740993", "2.5"),
    ("9007199254740991", "-2.5"),
    ("16777217", "0.1"),
    ("-16777217", "0.1"),
    ("16777216", "-0.1"),
    ("-16777216", "-0.1"),
    ("18446744073709551615", "7.5"),
    ("0.07", "18446744073709551615"),
    ("-0.07", "18446744073709551615"),
    ("-0.3", "77"),
    ("-5", "7"),
)
REMAINDER_DIVISORS: tuple[str | None, ...] = (
    "0.07",
    "1e-20",
    "-1e-20",
    "3",
    "-3",
    "0",
    "-0.0",
    "inf",
    "nan",
    None,
    LOWEST_FLOAT,
)
WHOLE_FROM: tuple[int, int] = (2**52, 2**53)
BESIDE_REMAINDER: str = repr(2.0**127)
NEGATE_FLOAT: str = "negate a floating-point number"
ROUND_FLOAT: str = "round a floating-point number"
ROUND_DECIMALS: str = "round a floating-point number to decimals"
ROUND_TENS: str = "round a floating-point number to tens"
ROUND_TO_BIGINT: str = "round a floating-point number into a BIGINT"
ENDS: str = "ends"
POSSIBLE: str = "possible"
SMALL_BITS: int = 32
ZERO: str = "zero"
KEEPS_SIGN: str = "keeps its sign"
AS_FLOAT: str = "number as floating point"
RULE: str = "rule"
ON_ZERO: str = "on_zero"
ERROR: str = "error"
NULL_ON_ZERO: str = "NULL"
ERROR_EVEN_FOR_NULL: str = "error even for NULL"
ZERO_EVEN_FOR_NULL: str = "zero even for NULL"
NULL_OR_TOO_LARGE: str = "NULL, also when too large"
ZERO_OR_TOO_LARGE: str = "zero, also when too large"
ANSWERS_TOO_LARGE: tuple[str, ...] = (NULL_OR_TOO_LARGE, ZERO_OR_TOO_LARGE)
SAFE_ON_ZERO: tuple[str, ...] = (NULL_ON_ZERO, ZERO, ZERO_EVEN_FOR_NULL)
ERROR_UNLESS_NAN: str = "error unless NaN"
INFINITY: str = "infinity"
INFINITY_OR_NAN: str = "infinity or NaN"
INFINITY_OR_ZERO: str = "infinity or zero"
ERROR_OR_ZERO: str = "error or zero"
NULL_OR_ZERO: str = "NULL or zero"
DIGITS_THEN_DIVIDE: str = "digits, then divide"
ROUNDING: str = "rounding"
STEPS: str = "steps"
EXACT_STEPS: str = "exact"
NULL_STEPS: str = "exact, NULL when too large"
PAST: str = "past"
OWN_LIMITS: dict[str, str] = {"postgres": ERROR, "bigquery": ERROR_OR_ZERO}
NEVER_FAILS_PAST: dict[str, tuple[str, ...]] = {
    "postgres": (LONG_SIDE, ERROR_FUNCTION, ERROR_REST),
    BIGQUERY: (LIST_LENGTH,),
}
SAFE_STEPS_ON: tuple[str, ...] = ("snowflake", "databricks", "bigquery", "clickhouse", "duckdb")
SAFE_EVERYWHERE: tuple[str, ...] = (COSECANT,)
OWN_FREE_DIVIDE: tuple[str, ...] = ("bigquery",)
WRAPS: str = "wraps"
NULL_PAST: str = "NULL"
MULTIPLE_BELOW: str = "multiple below"
WRAPS_BEFORE_CUT: str = "wraps before digits are cut"
DEFAULTS: dict[str, Any] = {
    STEPS: EXACT_STEPS,
    PAST: ERROR,
    NAN: NO_NAN,
    FAILS: NEVER,
    LETTERS: CAPITAL,
    WHOLE_GROUPS_OF: 1,
}
SIGNED_128: str = "signed 128-bit"
HELD_128: str = "exact, held in 128 bits"
HELD_128_LIMIT: int = 2**127
MISSED_DIVIDEND: dict[str, tuple[str, ...]] = {
    "snowflake": (DIVIDE, REMAINDER, FLOAT_DIVIDE),
    "databricks": (DIVIDE, WHOLE_DIVIDE, REMAINDER, FLOAT_DIVIDE),
    BIGQUERY: (DIVIDE, REMAINDER, FLOAT_DIVIDE),
}
MISSED_DIVISOR: dict[str, tuple[str, ...]] = {
    "snowflake": (DIVIDE, REMAINDER, FLOAT_DIVIDE),
    "databricks": (DIVIDE, FLOAT_DIVIDE),
    BIGQUERY: (DIVIDE, WHOLE_DIVIDE, REMAINDER, FLOAT_DIVIDE),
}
BIGNUMERIC_DIGITS: int = 76
BIGNUMERIC: tuple[int, int] = (BIGNUMERIC_DIGITS, 38)
SETTINGS: dict[str, tuple[str, ...]] = {
    DIVIDE: (ROUNDING, ON_ZERO),
    ROUND_QUOTIENT: (DIGITS, ROUNDING),
    WHOLE_DIVIDE: (ON_ZERO,),
    REMAINDER: (REST_SIGN, ON_ZERO, FAILS),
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
    DECIMAL_ROOT: (KEEPS, BELOW_ZERO),
    DECIMAL_POWER: (EXPONENT,),
    **dict.fromkeys(FLOAT_CHECKS, (CHECKED_NULL,)),
    TRUTH_AS_NUMBER: (),
    REPLACE_FLOAT: (REPLACES, WORKED_OUT),
    POWER: (
        ZERO_TO_NEGATIVE,
        ZERO_TO_MINUS_INFINITY,
        NEGATIVE_TO_FRACTION,
        MINUS_INFINITY_TO_FRACTION,
        NEGATIVE_TO_NAN,
        ONE,
        PAST,
        MAX_ULPS,
        MAX_ULPS_NEAR_ONE,
    ),
    LONG_SIDE: (PAST, MAX_ULPS),
    LOG_OF_ONE_PLUS: (MINUS_ONE_AND_BELOW, PAST, MAX_ULPS),
    SECANT: (PAST, MAX_ULPS),
    COSECANT: (AT_ZERO, PAST, MAX_ULPS),
    ERROR_FUNCTION: (PAST, MAX_ULPS),
    ERROR_REST: (PAST, MAX_ULPS),
    GAMMA: (AT_POLE, PAST, MAX_ULPS),
    LOG_GAMMA: (AT_POLE, PAST, MAX_ULPS),
    POWER_OF_TWO: (PAST, MAX_ULPS),
    ROUND: (DIGITS, ROUNDING, PAST),
    **dict.fromkeys(EXTREMES, (NULLS,)),
    **dict.fromkeys(FLOAT_EXTREMES, (NULLS, NAN)),
    COUNT_BITS: (COUNTED,),
    WHOLE_POWER: (BASE,),
    BUCKET: (),
    BUCKET_FLOAT: (NAN,),
    WHOLE_DIGITS: (BASE, DIGITS_BELOW_ZERO, LETTERS, WHOLE_GROUPS_OF),
    REPLACE_WHOLE: (REPLACED, WITH),
    **dict.fromkeys(COMMON, (PAST, FAILS)),
    CAST_WHOLE: (PAST, CHECKED_NULL),
    CAST_DECIMAL: (CHECKED_NULL,),
    CAST_FLOAT: (),
    SEEDED: (SEEDED_FUNCTION,),
    LIST_LENGTH: (LENGTH_OF, PAST, LIST_NULLS),
    LIST_PRODUCT: (EMPTY_PRODUCT, PAST, LIST_NULLS),
    NEGATE_WHOLE: (PAST,),
    ROUND_WHOLE: (DIGITS, ROUNDING, PAST),
    AS_DECIMAL: (),
    **dict.fromkeys(WHOLE_OPERATIONS, (PAST,)),
    **dict.fromkeys(FLOAT_OPERATIONS, (PAST,)),
    FLOAT_DIVIDE: (ON_ZERO, PAST),
    FLOAT_REMAINDER: (RULE, ON_ZERO, PAST),
    NEGATE_FLOAT: (),
    ROUND_FLOAT: (ROUNDING, ZERO),
    ROUND_DECIMALS: (DIGITS, ROUNDING, RULE, ZERO),
    ROUND_TENS: (DIGITS, ROUNDING, RULE, ZERO),
    ROUND_TO_BIGINT: (ROUNDING,),
    AS_FLOAT: (RULE,),
}
INTEGER: str = "integer"
UNSCALED: str = "unscaled"
DOUBLE: str = "double"
DIVIDE_BY_ZERO: str = "division by zero"
CAST_OF_NULL: str = "cast of NULL"
NULL_OR_ERROR: str = "NULL or error"
KEPT_UNDER_NULL: str = "0"
NEGATIVE_ROOT: str = "square root of a negative number"
NUMBER_BELOW_ZERO: str = "number below zero"
ZERO_POWER: str = "zero to a negative power"
INVALID_POWER: str = "invalid power of a negative base"
POWER_DIGITS: str = "last digits of a power"
DROPPED_POWER_DIGITS: str = "PostgreSQL drops last digits of a power"
MATHS_DIGITS: str = "last digits of a maths function"
LENGTH_DIGITS: str = "last digits of a vector's length"
LAST_DIGITS: dict[str, str] = {
    POWER: POWER_DIGITS,
    LIST_LENGTH: LENGTH_DIGITS,
    **dict.fromkeys(MATHS_LIMITS, MATHS_DIGITS),
}
NULL_OVER_ZERO: str = "NULL divided by zero"
NULL_WHEN_LARGE: str = "NULL for an answer too large"
QUOTIENT_DECIMALS: str = "decimals of a PostgreSQL divide"
ROUNDED_TWICE: str = "PostgreSQL divide rounded twice"
ROOT_DIGITS: str = "digits of a decimal's square root"
MISSED_ZERO: str = "divide by zero that went unnoticed"
MISSED_ROOT: str = "square root of a negative number that went unnoticed"
HIDDEN_LIMITS: str = "NULL where a side does not fit in floating point"
ROOT_PAST_LIMITS: str = "NULL for the square root of a divide too large below zero"
MISSED_LARGE: str = "number too large that went unnoticed"
OWN_WIDTH: str = "the source's own width"
MISSED_FAILURES: tuple[str, ...] = (MISSED_ZERO, MISSED_ROOT, MISSED_LARGE)
WRAPPED: str = "ClickHouse answer that wrapped round"
COMMON_FAILS: str = "ClickHouse gcd or lcm that fails"
REMAINDER_FAILS: str = "ClickHouse remainder that fails"
FAILURE_NAMES: dict[str, str] = {
    ZERO_AND_LIMITS: COMMON_FAILS,
    SMALLEST_OVER_MINUS_ONE: REMAINDER_FAILS,
}
CAST_NULL: str = "ClickHouse cast that fails on NULL"
WRAPPED_PMOD: str = "Databricks pmod that wrapped round"
WRAPPED_ROUNDING: str = "rounding past 38 digits that wrapped round"
ROUNDED_DOWN: str = "ClickHouse rounded down on unsigned overflow"
TOO_LARGE: str = "answer too large for its type"
TOO_LARGE_ELSEWHERE: str = "answer too large for the other warehouse"
FLOAT_LIMITS: str = "outside what floating point holds"
ROUNDED_HALVES: str = "halves of a floating-point number rounded to decimals"
DROPS_SIGN: str = "has no sign"
ROUNDS_BY: dict[str, tuple[str, str]] = {
    "bigquery": (EXACT_NUMBER, KEEPS_SIGN),
    "clickhouse": (EXACT_NUMBER, KEEPS_SIGN),
    "databricks": (EXACT_NUMBER, KEEPS_SIGN),
    "postgres": (SHORTEST_TEXT, DROPS_SIGN),
    "snowflake": (NEAREST_PRODUCT, DROPS_SIGN),
}
TENS_BY: dict[str, str] = {
    "bigquery": EXACT_NUMBER,
    "clickhouse": SHORTEST_TEXT,
    "duckdb": SHORTEST_TEXT,
    "postgres": EXACT_NUMBER,
    "snowflake": EXACT_NUMBER,
}
EVEN_BY: dict[str, tuple[str, str]] = {
    "bigquery": (EXACT_NUMBER, DROPS_SIGN),
    "clickhouse": (SHORTEST_TEXT, DROPS_SIGN),
    "databricks": (SHORTEST_TEXT, DROPS_SIGN),
    "postgres": (SHORTEST_TEXT, DROPS_SIGN),
    "snowflake": (EXACT_NUMBER, DROPS_SIGN),
}
TENS_EVEN_BY: dict[str, str] = {**TENS_BY, "postgres": SHORTEST_TEXT}
ZERO_SIGN: str = "sign of a zero on BigQuery"
ZERO_SIGN_INSIDE: str = "number changed by the sign of a zero on BigQuery"
ZERO_SIGNS: frozenset[str] = frozenset({ZERO_SIGN, ZERO_SIGN_INSIDE})
PASSES_ZERO_ON: tuple[str, ...] = (SIGN_FLOAT, SQUARE_ROOT, LOG_OF_ONE_PLUS, ERROR_FUNCTION)
NO_ZERO_ANSWERS: tuple[str, ...] = (
    *FLOAT_CHECKS,
    TRUTH_AS_NUMBER,
    BUCKET_FLOAT,
    ROUND_TO_BIGINT,
    SECANT,
    COSECANT,
)
LONG_DIGITS: str = "last bit of a long ClickHouse number"
OVERFLOWS: frozenset[str] = frozenset({TOO_LARGE, TOO_LARGE_ELSEWHERE})
FEWEST_DECIMALS: int = 16
MOST_DECIMALS: int = 20
MAX_PRECISION: int = 38
UNITS_HELD: dict[str, int] = {"snowflake": 10**38, "databricks": 10**38, "duckdb": 10**38}
UNITS_IN_38_DIGITS: dict[str, int] = UNITS_HELD | {"postgres": 10**38, CLICKHOUSE: 2**127}
HOLDS_PAST_ITS_DIGITS: frozenset[str] = frozenset({BIGQUERY, CLICKHOUSE})
INT64_BITS: int = 64
BIGINT_LIMIT: Fraction = Fraction(2**63)
BIGNUMERIC_LIMIT: Fraction = Fraction(2**255, 10**38)
LARGEST_GAP: Fraction = Fraction(5, 10**17)
OUT_OF_RANGE: str = "out of range"

EXACT: str = "exact"
KNOWN_DIFFERENCE: str = "known_difference"
OVERFLOW_DIFFERS: str = "overflow_differs"
BOTH_DIFFER: str = "known_difference_and_overflow_differs"
KEPT_AS_WRITTEN: str = "kept_as_written"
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
    KEPT_AS_WRITTEN,
    REFUSED,
    NOT_READ,
    NOT_TESTED,
    WRONG,
)
REFUSALS: tuple[str, ...] = ("Unsupported", "UnsupportedTypes")
BESIDE_ROUNDED: tuple[str, ...] = ("1", "-2.5", "NaN")
BESIDE_IN_SUM: tuple[str, ...] = ("0", "1")
BESIDE_IN_PRODUCT: tuple[str, ...] = ("1", "-3")
CAST_PAIRS: tuple[tuple[str | None, str | None], ...] = (
    *product(("1e-200", "-1e-200"), ("1e-200", "1e200")),
    *product(("1e-160", "1e200"), ("1e-160", "1e200")),
    *product(("1e-30", "-1e-30", "1e30"), ("1e-30", "1e30")),
    *product(("1e-20", "1e10"), ("1e-20", "1e10")),
    *product((None, "1", "0"), ("0", "-0.0")),
    *product((None, "0", "1"), (None, "1", "8", "1e-200")),
)
