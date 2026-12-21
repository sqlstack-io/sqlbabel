"""The ABIs of the Python functions converted SQL calls, and the types and duckdb they cross in."""

from __future__ import annotations

import datetime
import decimal

SCALAR_ABI: str = "scalar-v1"
XML_ABI: str = "xml-v1"
DIGEST_ABI: str = "digest-v1"
SHA2_HANDLER: str = "__SQLBABEL_SHA2"
VARIANT_ABI: str = "variant-json-v1"
CROSSING_DIVERGENCE: str = "python_value_crossing"
VARCHAR_TYPE: str = "VARCHAR"
BOOLEAN_TYPE: str = "BOOLEAN"
TEXT_HOLDING: str = VARCHAR_TYPE
DOUBLE_TYPE: str = "DOUBLE"
WHOLE_SCALE_SUFFIX: str = ",0)"
DECIMAL_PREFIX: str = "DECIMAL("
TEXT_LEAVES: tuple[type, ...] = (decimal.Decimal, datetime.date, bytes)
PINNED_DUCKDB_VERSION: str = "2.0.1"
EXPONENT_MARK: str = "E"
IMMUTABLE: str = "immutable"
RETURNS_NULL: str = "returns_null"
LARGEST_EXACT_FLOAT_INTEGER: int = 2**53
TEXT_ENCODING: str = "utf-8"

XML_BOOLEANS: dict[str, bool] = {"true": True, "false": False}
XML_PRESERVE: str = "preserve"
DECIMAL_POINT: str = "."
