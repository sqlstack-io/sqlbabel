"""The native module's JSON reports as typed results."""

from __future__ import annotations

import json
import os
from collections.abc import Callable, Mapping
from typing import Any

from sqlbabel.api.exceptions import SqlBabelError
from sqlbabel.api.models import ConvertOptions, Diagnostic, Span


def loaded(call: Callable[[], str]) -> dict[str, Any]:
    """The native call's JSON, with its errors raised as `SqlBabelError`."""
    try:
        text: str = call()
    except ValueError as error:
        raise SqlBabelError(str(error)) from None
    return json.loads(text)


def path_argument(value: str | os.PathLike[str] | None) -> str | None:
    """A path argument as the native module takes it."""
    return None if value is None else os.fspath(value)


def diagnostic(fields: Mapping[str, Any]) -> Diagnostic:
    """A diagnostic from its JSON fields."""
    span: Mapping[str, int] | None = fields["span"]
    return Diagnostic(
        code=fields["code"],
        name=fields["name"],
        alias=fields["alias"],
        severity=fields["severity"],
        message=fields["message"],
        span=None if span is None else Span(**span),
        label=fields["label"],
        notes=tuple(fields["notes"]),
        help=fields["help"],
    )


def convert_request(options: ConvertOptions) -> dict[str, Any]:
    """The native request for `options`, one key per command-line flag."""
    return {
        "project": path_argument(options.project),
        "schema": None if options.schema is None else dict(options.schema),
        "config": path_argument(options.config),
        "no_config": options.no_config,
        "session": dict(options.session),
        "strict": options.strict,
        "python_runtime": options.python_runtime,
        "allow": dict(options.allow),
        "allow_location": options.allow_location,
        "overrides": path_argument(options.overrides),
        "verified_overrides": dict(options.verified_overrides),
        "bindings": dict(options.bindings),
        "compact": options.compact,
        "max_call_depth": options.max_call_depth,
        "no_bind_check": not options.bind_check,
        "dialect": options.dialect,
        "target": options.target,
        "view": options.view,
    }
