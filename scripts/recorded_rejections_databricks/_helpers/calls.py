"""The calls a verify run shows Databricks rejecting where their rewrite has no SQL."""

from __future__ import annotations

import re

from scripts.recorded_rejections_databricks.constants import (
    HEADER,
    REFUSED_VERDICT,
    REWRITE_MISS,
    UNIT_MISS,
)


def recorded_calls(verify: dict[str, list[dict[str, object]]]) -> list[str]:
    """Each `NAME(TYPES)` refused on a recorded compile-time rejection, sorted."""
    calls: set[str] = set()
    for case in verify["cases"]:
        if case.get("verdict") != REFUSED_VERDICT or not case.get("snowflake_rejected"):
            continue
        reasons: object = case.get("reasons", [])
        for reason in reasons if isinstance(reasons, list) else []:
            match: re.Match[str] | None = REWRITE_MISS.search(str(reason)) or UNIT_MISS.search(
                str(reason)
            )
            if match:
                calls.add(f"{match.group(1)}({match.group(2)})")
    return sorted(calls)


def table_text(calls: list[str]) -> str:
    """The table file: its header, then one call per line."""
    return HEADER + "".join(f"{call}\n" for call in calls)
