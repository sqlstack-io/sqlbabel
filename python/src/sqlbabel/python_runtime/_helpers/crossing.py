"""Values crossing between SQL and a handler, as Snowflake passes and stores them."""

from __future__ import annotations

import datetime
import decimal
import inspect
import json
from collections.abc import Sequence
from typing import Any

from sqlbabel.python_runtime.constants import (
    BOOLEAN_TYPE,
    DECIMAL_PREFIX,
    DOUBLE_TYPE,
    EXPONENT_MARK,
    LARGEST_EXACT_FLOAT_INTEGER,
    TEXT_ENCODING,
    TEXT_LEAVES,
    VARCHAR_TYPE,
    VARIANT_ABI,
    WHOLE_SCALE_SUFFIX,
    XML_ABI,
)
from sqlbabel.python_runtime.exceptions import CrossingError
from sqlbabel.python_runtime.types import Handler


def wrapped(*, handler: Handler, abi: str, arguments: Sequence[str], returns: str) -> Handler:
    """`handler` with arguments read as Snowflake passes them and its result checked."""
    whole: list[bool] = [is_whole_number(argument) for argument in arguments]

    def call(*values: Any) -> Any:
        passed: list[Any] = [
            int(value) if is_whole and value is not None else value
            for value, is_whole in zip(values, whole, strict=True)
        ]
        if abi == XML_ABI and any(value is None for value in passed):
            return None
        result: Any = handler(*passed)
        if abi == VARIANT_ABI:
            return variant_text(result)
        checked: Any = scalar_result(result=result, returns=returns)
        if checked is not None and returns.upper() == DOUBLE_TYPE:
            return repr(float(checked))
        return checked

    call.__dict__["__signature__"] = inspect.Signature(
        [
            inspect.Parameter(f"argument_{index}", inspect.Parameter.POSITIONAL_ONLY)
            for index in range(len(arguments))
        ]
    )
    return call


def is_whole_number(duckdb_type: str) -> bool:
    """Whether `duckdb_type` is a DECIMAL of scale 0."""
    upper: str = duckdb_type.replace(" ", "").upper()
    return upper.startswith(DECIMAL_PREFIX) and upper.endswith(WHOLE_SCALE_SUFFIX)


def scalar_result(*, result: Any, returns: str) -> Any:
    """`result` when it crosses into `returns` as recorded, else raise."""
    if result is None:
        return None
    upper: str = returns.replace(" ", "").upper()
    is_int: bool = isinstance(result, int) and not isinstance(result, bool)
    crosses: bool = (
        isinstance(result, str)
        if upper == VARCHAR_TYPE
        else isinstance(result, bool)
        if upper == BOOLEAN_TYPE
        else isinstance(result, float) or (is_int and abs(result) <= LARGEST_EXACT_FLOAT_INTEGER)
        if upper == DOUBLE_TYPE
        else is_int or exact_decimal(result=result, duckdb_type=upper)
        if upper.startswith(DECIMAL_PREFIX)
        else False
    )
    if not crosses:
        raise CrossingError(f"a Python {type(result).__name__} {result!r} returned as {returns}")
    return result


def exact_decimal(*, result: Any, duckdb_type: str) -> bool:
    """Whether `result` is a finite Decimal within `duckdb_type`'s scale."""
    if not isinstance(result, decimal.Decimal) or not result.is_finite():
        return False
    scale: int = int(duckdb_type.rstrip(")").split(",")[1])
    exponent: int = int(result.as_tuple().exponent)
    return exponent <= 0 and -exponent <= scale


def variant_text(value: Any) -> str:
    """`value` as JSON text Snowflake reads as the VARIANT it stores, or raise."""
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, str):
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, datetime.datetime) and value.tzinfo is not None:
        raise CrossingError("a Python datetime with a time zone in a VARIANT")
    if isinstance(value, datetime.datetime) and value.microsecond == 0:
        raise CrossingError("a Python datetime without a fraction of a second in a VARIANT")
    if isinstance(value, decimal.Decimal) and EXPONENT_MARK in str(value).upper():
        raise CrossingError("a Python Decimal in exponent form in a VARIANT")
    if isinstance(value, TEXT_LEAVES):
        return json.dumps(str(value), ensure_ascii=False)
    if isinstance(value, list | tuple):
        return "[" + ",".join(variant_text(item) for item in value) + "]"
    if isinstance(value, dict):
        return object_text(value)
    raise CrossingError(f"a Python {type(value).__name__} in a VARIANT")


def object_text(value: dict[Any, Any]) -> str:
    """A dict as a JSON object: int keys as their digits, members sorted by their keys' bytes."""
    members: dict[str, Any] = {}
    for key, item in value.items():
        is_text: bool = isinstance(key, str)
        is_int: bool = isinstance(key, int) and not isinstance(key, bool)
        if not (is_text or is_int):
            raise CrossingError(f"a Python dict with a {type(key).__name__} key in a VARIANT")
        if str(key) in members:
            raise CrossingError("a Python dict with two keys of one spelling in a VARIANT")
        members[str(key)] = item
    keys: list[str] = sorted(members, key=lambda key: key.encode(TEXT_ENCODING))
    written: list[str] = [
        f"{json.dumps(key, ensure_ascii=False)}:{variant_text(members[key])}" for key in keys
    ]
    return "{" + ",".join(written) + "}"
