"""`convert`: what `sqlbabel convert` reports, with one option per command-line flag."""

from __future__ import annotations

import json
from typing import Any

from sqlbabel._native import convert_json
from sqlbabel.api._helpers.reports import convert_request, diagnostic, loaded
from sqlbabel.api.constants import DEFAULT_PATH
from sqlbabel.api.models import Conversion, ConvertOptions


def convert(
    *, sql: str, options: ConvertOptions | None = None, path: str = DEFAULT_PATH
) -> Conversion:
    """Convert `sql` or refuse it as `sqlbabel convert` does; exit-2 failures raise."""
    chosen: ConvertOptions = options or ConvertOptions()
    request: dict[str, Any] = convert_request(chosen)
    result: dict[str, Any] = loaded(lambda: convert_json(sql, json.dumps(request), path))
    report: dict[str, Any] = result["report"]
    return Conversion(
        converted=report["converted"],
        sql=report["sql"],
        macros=tuple(report["macros"]),
        profile=report["profile"],
        diagnostics=tuple(diagnostic(refusal) for refusal in report["refusals"]),
        divergences={name: tuple(uses) for name, uses in report["divergences"].items()},
        assumptions=tuple(report["assumptions"]),
        divergence_failures=dict(report["divergence_failures"]),
        notes=tuple(report["notes"]),
        rendered=result["rendered"],
        report=report,
        setup=tuple(report["setup"]),
    )
