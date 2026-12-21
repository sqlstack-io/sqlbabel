"""Replay flow results and a missing session variable through the recorder."""

from __future__ import annotations

import hashlib
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, call

import pyarrow as pa
import pytest
from snowflake.connector.errors import NotSupportedError, ProgrammingError

from sqlbabel_record.recording.models import WarehouseFailure
from sqlbabel_record.snowflake.classes.snowflake_session import SnowflakeSession
from tests.unit.recorder.src.sqlbabel_record.snowflake._test_types import (
    FlowReceiptTestCase,
    MetadataPipeTestCase,
    UnsetReceiptTestCase,
)
from tests.unit.recorder.src.sqlbabel_record.snowflake.helpers import context_cursor, record_receipt

_INPUT: str = "WITH input AS (\n  SELECT 1 AS ordinal\n)\n"
_QUERY: str = "00000000-0000-0000-0000-000000000001"


@pytest.mark.parametrize(
    "test_case",
    (
        MetadataPipeTestCase(
            description="describe the pipe instead of explaining its result reference",
            sql='SHOW PRIMARY KEYS IN TABLE items ->> SELECT "column_name" FROM $1',
            error=None,
            expected_errno=None,
        ),
        MetadataPipeTestCase(
            description="resolve the name column of a stage listing",
            sql='LIST @inbox ->> SELECT "name" AS FILE_NAME FROM $1 ORDER BY 1',
            error=None,
            expected_errno=None,
        ),
        MetadataPipeTestCase(
            description="preserve a compilation failure from the connector",
            sql='DESC TABLE items ->> SELECT "missing" FROM $1',
            error=ProgrammingError(errno=904, sqlstate="42000"),
            expected_errno=904,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_metadata_pipe_when_compiling_then_describe_without_execution(
    test_case: MetadataPipeTestCase,
) -> None:
    connection: Mock = Mock()
    cursor: Mock = connection.cursor.return_value
    cursor.describe.return_value = ()
    cursor.describe.side_effect = test_case.error
    failure: WarehouseFailure | None = SnowflakeSession(connection).compile_failure(test_case.sql)
    assert getattr(failure, "errno", None) == test_case.expected_errno
    cursor.describe.assert_called_once_with(test_case.sql)
    cursor.execute.assert_not_called()


@pytest.mark.parametrize(
    "test_case",
    (
        FlowReceiptTestCase(
            description="scan the JSON result of a local result set once",
            sql="EXECUTE IMMEDIATE $$DECLARE stmt VARCHAR DEFAULT 'SELECT 41'; res RESULTSET; "
            "BEGIN res := (EXECUTE IMMEDIATE :stmt); RETURN TABLE(res); END;$$",
            expected_rows={"41": [41]},
        ),
        FlowReceiptTestCase(
            description="restore the original order after a reversed scan",
            sql=_INPUT
            + "SELECT column1 AS id, column2 AS units FROM VALUES (1, NULL), (2, -9) ->> "
            "SELECT id, units FROM $1 ORDER BY id",
            expected_rows={"ID": [1, 2], "UNITS": [None, -9]},
        ),
        FlowReceiptTestCase(
            description="preserve values from different segments",
            sql=_INPUT + "SELECT 17 AS n ->> SELECT n + 4 AS n FROM $1 ->> "
            "SELECT a.n AS first_n, b.n AS second_n FROM $2 AS a CROSS JOIN $1 AS b",
            expected_rows={"FIRST_N": [17], "SECOND_N": [21]},
        ),
        FlowReceiptTestCase(
            description="keep the final projection order",
            sql=_INPUT
            + "SELECT column1 AS id, column2 AS units FROM VALUES (1, 8), (2, -3) WHERE column1 = 2 "
            "->> SELECT $2 AS units, $1 AS id FROM $1",
            expected_rows={"UNITS": [-3], "ID": [2]},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_json_flow_when_recording_then_arrow_preserves_order(
    test_case: FlowReceiptTestCase, tmp_path: Path
) -> None:
    rows: dict[str, list[int | None]] = test_case.expected_rows
    original: Mock = Mock(sfqid=_QUERY, description=())
    original.fetch_arrow_all.side_effect = NotSupportedError()
    original.fetchall.return_value = list(zip(*rows.values(), strict=True))
    scan: Mock = Mock(sfqid="00000000-0000-0000-0000-000000000002")
    scan.description = tuple(
        SimpleNamespace(
            name=name, type_code=0, precision=38, scale=0, internal_size=None, is_nullable=True
        )
        for name in rows
    )
    scan.fetch_arrow_all.return_value = pa.table({k: v[::-1] for k, v in rows.items()})
    connection: Mock = Mock()
    connection.cursor.side_effect = [Mock(), context_cursor(), context_cursor(), original, scan]
    statement: str = test_case.sql
    summary, receipt = record_receipt(
        directory=tmp_path, connection=connection, statement=statement
    )
    original.execute.assert_called_once_with(statement)
    scan.execute.assert_called_once_with(f"SELECT * FROM TABLE(RESULT_SCAN('{_QUERY}'))")
    assert summary.recorded == 1 and summary.failures == 0
    assert receipt["query_id_sha256"] == hashlib.sha256(_QUERY.encode()).hexdigest()
    data: bytes = (tmp_path / f"{receipt['case_hash']}.arrow").read_bytes()
    assert hashlib.sha256(data).hexdigest() == receipt["arrow_sha256"]
    assert pa.ipc.open_file(data).read_all().to_pydict() == test_case.expected_rows


@pytest.mark.parametrize(
    "test_case",
    (
        UnsetReceiptTestCase(
            description="missing variable after UNSET",
            expected_errno=2211,
            expected_sqlstate="02000",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_unset_when_recording_then_error_keeps_sqlstate(
    test_case: UnsetReceiptTestCase, tmp_path: Path
) -> None:
    setup: tuple[str, ...] = ("SET amount = 9", "UNSET amount")
    statement: str = _INPUT + "SELECT $amount AS r"
    cursor: Mock = Mock()
    cursor.execute.side_effect = [
        None,
        None,
        ProgrammingError(
            msg="Session variable '$AMOUNT' does not exist",
            errno=2211,
            sqlstate="02000",
            sfqid=_QUERY,
        ),
    ]
    connection: Mock = Mock()
    connection.cursor.side_effect = [cursor, cursor, cursor, context_cursor(), context_cursor()]
    summary, receipt = record_receipt(
        directory=tmp_path, connection=connection, statement=statement, setup=setup
    )
    assert cursor.execute.call_args_list == [call(sql) for sql in (*setup, statement)]
    assert summary.recorded == 1 and summary.failures == 1
    assert receipt["query_id_sha256"] == hashlib.sha256(_QUERY.encode()).hexdigest()
    assert (
        receipt["error"]["errno"] == test_case.expected_errno
        and receipt["error"]["sqlstate"] == test_case.expected_sqlstate
    )
