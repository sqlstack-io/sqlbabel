"""Choose the transport by schema, even for null cells."""

from typing import Any

import pytest

from scripts.databricks_receipts.exceptions import RefereeError
from scripts.duckdb_databricks.main.record import record_result
from tests.unit.scripts.duckdb_databricks._test_types import FallbackTestCase, TransportTestCase


@pytest.mark.parametrize(
    "test_case",
    [
        TransportTestCase(description="instant", kind="TIMESTAMP", expected_arrow=True),
        TransportTestCase(description="local", kind="TIMESTAMP_NTZ", expected_arrow=True),
        TransportTestCase(description="clock", kind="TIME(6)", expected_arrow=True),
        TransportTestCase(description="nested", kind="ARRAY<TIME(3)>", expected_arrow=True),
        TransportTestCase(description="text", kind="STRING", expected_arrow=False),
    ],
    ids=lambda case: case.description,
)
def test_given_a_null_column_when_recording_then_its_type_selects_the_transport(
    test_case: TransportTestCase,
) -> None:
    result: dict[str, Any] = {
        "state": "SUCCEEDED",
        "columns": [
            {"type_name": "INT", "type_text": "INT"},
            {"type_name": test_case.kind, "type_text": test_case.kind},
        ],
        "rows": [["1", None]],
    }
    arrow: dict[str, Any] = {**result, "result_format": "ARROW_STREAM"}

    recorded: dict[str, Any] = record_result(result=result, read_arrow=lambda: arrow)

    assert (recorded is arrow) == test_case.expected_arrow


@pytest.mark.parametrize(
    "test_case",
    [
        FallbackTestCase(
            description="unsupported column", kind="TIMESTAMP", expected_error="ARROW_STREAM"
        )
    ],
    ids=lambda case: case.description,
)
def test_given_an_unsupported_arrow_result_when_recording_then_json_is_rejected(
    test_case: FallbackTestCase,
) -> None:
    result: dict[str, Any] = {
        "state": "SUCCEEDED",
        "columns": [{"type_name": test_case.kind, "type_text": test_case.kind}],
        "rows": [["2016-07-30T12:34:56.789Z"]],
    }

    with pytest.raises(RefereeError) as error:
        record_result(result=result, read_arrow=lambda: result)
    assert test_case.expected_error in str(error.value)
