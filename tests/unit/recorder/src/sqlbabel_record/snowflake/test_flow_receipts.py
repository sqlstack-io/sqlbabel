"""Replay flow results and a missing session variable through the recorder."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock

import pyarrow as pa
import pytest
from snowflake.connector.errors import NotSupportedError, ProgrammingError

from sqlbabel_record.recording.main.record_pending import record_pending
from sqlbabel_record.recording.models import PendingCase
from sqlbabel_record.snowflake.classes.snowflake_session import SnowflakeSession

_INPUT = "WITH input AS (\n  SELECT 1 AS ordinal\n)\n"
_QUERY = "00000000-0000-0000-0000-000000000001"


@pytest.mark.parametrize(
    ("sql", "rows"),
    [
        (
            "SELECT column1 AS id, column2 AS units FROM VALUES (1, NULL), (2, -9) ->> "
            "SELECT id, units FROM $1 ORDER BY id",
            {"ID": [1, 2], "UNITS": [None, -9]},
        ),
        (
            "SELECT 17 AS n ->> SELECT n + 4 AS n FROM $1 ->> "
            "SELECT a.n AS first_n, b.n AS second_n FROM $2 AS a CROSS JOIN $1 AS b",
            {"FIRST_N": [17], "SECOND_N": [21]},
        ),
        (
            "SELECT column1 AS id, column2 AS units FROM VALUES (1, 8), (2, -3) WHERE column1 = 2 "
            "->> SELECT $2 AS units, $1 AS id FROM $1",
            {"UNITS": [-3], "ID": [2]},
        ),
        ("SELECT $amount AS r", None),
    ],
)
def test_flow_receipts(tmp_path: Path, sql: str, rows: dict[str, list[int | None]] | None) -> None:
    statement = _INPUT + sql
    setup = () if rows else ("SET amount = 9", "UNSET amount")
    digest = hashlib.sha256(statement.encode()).hexdigest()
    case = PendingCase(
        digest,
        "example.toml#one",
        "snowflake",
        (),
        statement,
        "v2.0.0",
        setup=setup,
        compile_error=rows is None,
    )
    connection = Mock()
    cursor = connection.cursor.return_value
    calls: list[str] = []

    def execute(query: str) -> Mock:
        calls.append(query)
        cursor.fetchall.return_value = []
        cursor.description = (
            (SimpleNamespace(name="key"), SimpleNamespace(name="value"))
            if query == "SHOW PARAMETERS IN SESSION"
            else ()
        )
        cursor.sfqid = _QUERY
        if query == statement:
            if rows is None:
                raise ProgrammingError(
                    msg="Session variable '$AMOUNT' does not exist",
                    errno=2211,
                    sqlstate="02000",
                    sfqid=_QUERY,
                )
            cursor.fetch_arrow_all.side_effect = NotSupportedError()
            cursor.fetchall.return_value = list(zip(*rows.values(), strict=True))
        elif query == f"SELECT * FROM TABLE(RESULT_SCAN('{_QUERY}'))" and rows:
            cursor.sfqid = "00000000-0000-0000-0000-000000000002"
            cursor.description = tuple(
                Mock(type_code=0, precision=38, scale=0, internal_size=None, is_nullable=True)
                for _ in rows
            )
            for column, name in zip(cursor.description, rows, strict=True):
                column.name = name
            cursor.fetch_arrow_all.side_effect = None
            cursor.fetch_arrow_all.return_value = pa.table({k: v[::-1] for k, v in rows.items()})
        return cursor

    cursor.execute.side_effect = execute
    cursor.fetchone.return_value = ("version",)
    summary = record_pending(
        cases=[case],
        results=tmp_path,
        open_session=lambda _: SnowflakeSession(connection),
        batch_size=1,
        clock=lambda: "2026-01-01T00:00:00Z",
    )
    assert summary.recorded == 1 and summary.failures == int(rows is None)
    assert calls.count(statement) == 1
    receipt = json.loads((tmp_path / f"{digest}.json").read_bytes())
    assert receipt["query_id_sha256"] == hashlib.sha256(_QUERY.encode()).hexdigest()
    if rows is None:
        assert calls[:3] == [*setup, statement]
        assert receipt["error"]["errno"] == 2211 and receipt["error"]["sqlstate"] == "02000"
    else:
        data = (tmp_path / f"{digest}.arrow").read_bytes()
        assert hashlib.sha256(data).hexdigest() == receipt["arrow_sha256"]
        assert pa.ipc.open_file(data).read_all().to_pydict() == rows
