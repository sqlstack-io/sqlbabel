"""Functions as a conversion report's `python_functions` lists them."""

from __future__ import annotations

from typing import Any


def function(
    *,
    abi: str = "scalar-v1",
    arguments: tuple[str, ...] = ("VARCHAR",),
    returns: str = "VARCHAR",
    null_input: str = "called",
    volatility: str = "volatile",
) -> dict[str, Any]:
    """One function named F, as the report lists it."""
    return {
        "name": "F",
        "abi": abi,
        "arguments": list(arguments),
        "returns": returns,
        "volatility": volatility,
        "null_input": null_input,
    }


def never_called(*_values: Any) -> Any:
    """A handler a call must not reach."""
    raise AssertionError("the handler ran")
