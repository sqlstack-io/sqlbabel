"""`convert_function`: what `sqlbabel function` reports for a SQL function's body."""

from __future__ import annotations

import json
from typing import Any

from sqlbabel._native import convert_function_json
from sqlbabel.api._helpers.reports import convert_request, diagnostic, loaded
from sqlbabel.api.constants import DEFAULT_PATH
from sqlbabel.api.models import ConvertOptions, FunctionConversion


def convert_function(
    *, name: str, body: str, options: ConvertOptions | None = None, path: str = DEFAULT_PATH
) -> FunctionConversion:
    """Convert the SQL function `name`'s `body` into a DuckDB macro as `sqlbabel function` does."""
    request: dict[str, Any] = convert_request(options or ConvertOptions())
    result: dict[str, Any] = loaded(
        lambda: convert_function_json(name, body, json.dumps(request), path)
    )
    report: dict[str, Any] = result["report"]
    divergences: dict[str, Any] = report.get("provenance", {}).get("divergences", {})
    return FunctionConversion(
        converted=report["converted"],
        name=report["name"],
        parameters=tuple(report.get("parameters", ())),
        body=report.get("body", ""),
        macros=tuple(report.get("macros", ())),
        diagnostics=tuple(diagnostic(refusal) for refusal in report["refusals"]),
        divergences={difference: tuple(uses) for difference, uses in divergences.items()},
        rendered=result["rendered"],
        report=report,
    )
