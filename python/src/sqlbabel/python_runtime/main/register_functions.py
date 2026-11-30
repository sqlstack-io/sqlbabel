"""`register_functions`: a conversion's project Python functions in a DuckDB connection."""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from typing import Any

from sqlbabel.python_runtime._helpers.crossing import wrapped
from sqlbabel.python_runtime.constants import (
    DOUBLE_TYPE,
    IMMUTABLE,
    PINNED_DUCKDB_VERSION,
    RETURNS_NULL,
    SCALAR_ABI,
    TEXT_HOLDING,
    VARIANT_ABI,
)
from sqlbabel.python_runtime.exceptions import RegistrationError
from sqlbabel.python_runtime.types import Handler


def register_functions(
    *, connection: Any, functions: Sequence[Mapping[str, Any]], handlers: Mapping[str, Handler]
) -> None:
    """Register a report's `python_functions` by their handlers, as converted SQL calls them.

    Registers none if one has an unknown ABI or no handler.
    """
    import duckdb

    if duckdb.__version__ != PINNED_DUCKDB_VERSION:
        raise RegistrationError(
            f"duckdb {duckdb.__version__} is installed; SQLBabel's runtime needs "
            f"{PINNED_DUCKDB_VERSION}, the release it links"
        )
    for function in functions:
        name: str = function["name"]
        abi: str = function["abi"]
        if abi not in (SCALAR_ABI, VARIANT_ABI):
            raise RegistrationError(f"function {name}: unknown ABI `{abi}`")
        if name not in handlers:
            raise RegistrationError(f"function {name}: no handler")
    for function in functions:
        name = function["name"]
        abi = function["abi"]
        arguments: list[str] = list(function["arguments"])
        declared: str = function["returns"]
        returns: str = (
            TEXT_HOLDING if abi == VARIANT_ABI or declared.upper() == DOUBLE_TYPE else declared
        )
        connection.create_function(
            name,
            wrapped(handler=handlers[name], abi=abi, arguments=arguments, returns=declared),
            [duckdb.sqltype(argument) for argument in arguments],
            duckdb.sqltype(returns),
            type="native",
            null_handling="default" if function["null_input"] == RETURNS_NULL else "special",
            side_effects=function["volatility"] != IMMUTABLE,
        )
