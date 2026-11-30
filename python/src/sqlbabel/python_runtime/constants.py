"""The ABIs and value rules of the Python functions converted SQL calls."""

from __future__ import annotations

import datetime
import decimal

SCALAR_ABI: str = "scalar-v1"
VARIANT_ABI: str = "variant-json-v1"
ABIS: frozenset[str] = frozenset({SCALAR_ABI, VARIANT_ABI})
CROSSING_DIVERGENCE: str = "python_value_crossing"
TEXT_HOLDING: str = "VARCHAR"
"""The type VARIANT and FLOAT results cross as; the converted SQL casts it, and DuckDB reads a returned NaN as NULL."""
DOUBLE_TYPE: str = "DOUBLE"
WHOLE_SCALE_SUFFIX: str = ",0)"
DECIMAL_PREFIX: str = "DECIMAL("
TEXT_LEAVES: tuple[type, ...] = (decimal.Decimal, datetime.date, bytes)
"""Python values Snowflake stores in a VARIANT as their str() text, as recorded."""
PINNED_DUCKDB_VERSION: str = "2.0.0"
"""The DuckDB release SQLBabel links; values cross as recorded only under it."""
IMMUTABLE: str = "immutable"
RETURNS_NULL: str = "returns_null"
LARGEST_EXACT_FLOAT_INTEGER: int = 2**53
TEXT_ENCODING: str = "utf-8"
