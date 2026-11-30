"""Replies the ClickHouse referee tests build."""

from __future__ import annotations

from scripts.clickhouse_receipts.models import Reply


def failed(code: int, message: str = "Code: {code}. DB::Exception: m.") -> Reply:
    """A failed reply with the code, its message formatted with it."""
    return Reply(ok=False, code=code, message=message.format(code=code), query_id="q1")
