"""Validate and order the rows of one returned partition."""

from __future__ import annotations

import math
from collections import Counter
from collections.abc import Iterator
from typing import Any

from sqlbabel.python_runtime._helpers.crossing import scalar_result
from sqlbabel.python_runtime.exceptions import (
    TableColumnsError,
)


def partition_key(values: tuple[Any, ...]) -> tuple[Any, ...]:
    """Share one NaN object so tuple keys group NaNs together without turning them into NULLs."""
    return tuple(
        math.nan if isinstance(value, float) and math.isnan(value) else value for value in values
    )


def table_rows(
    *, name: str, frame: Any, returns: list[tuple[str, str]]
) -> Iterator[tuple[Any, ...]]:
    expected: list[str] = [column for column, _ in returns]
    actual: list[str] = list(frame.columns)
    if Counter(actual) != Counter(expected):
        missing: list[str] = [column for column in expected if column not in actual]
        extra: list[str] = [column for column in actual if column not in expected]
        repeated: list[str] = [column for column, count in Counter(actual).items() if count > 1]
        raise TableColumnsError(
            f"function {name}: missing {missing}, extra {extra}, repeated {repeated}"
        )
    ordered: Any = frame[expected]
    rows: Any = (
        ordered.iter_rows()
        if hasattr(ordered, "iter_rows")
        else ordered.itertuples(index=False, name=None)
    )
    for values in rows:
        yield tuple(
            scalar_result(result=value, returns=kind)
            for value, (_, kind) in zip(values, returns, strict=True)
        )
