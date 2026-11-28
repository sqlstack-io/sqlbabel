"""`check`: what `sqlbabel check` reports."""

from __future__ import annotations

from typing import Any

from sqlbabel._native import check_json
from sqlbabel.api._helpers.reports import diagnostic, loaded
from sqlbabel.api.constants import DEFAULT_PATH
from sqlbabel.api.models import CheckResult


def check(*, sql: str, path: str = DEFAULT_PATH, max_call_depth: int | None = None) -> CheckResult:
    """Parse `sql` and find what Snowflake rejects, naming it `path`; no SQL raises."""
    result: dict[str, Any] = loaded(lambda: check_json(sql, path, max_call_depth))
    report: dict[str, Any] = result["report"]
    return CheckResult(
        ok=report["ok"],
        diagnostics=tuple(diagnostic(found) for found in report["diagnostics"]),
        rendered=result["rendered"],
    )
