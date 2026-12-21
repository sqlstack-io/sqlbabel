"""Check the public journal command without a warehouse."""

import json
from pathlib import Path
from unittest.mock import Mock

import pytest

from scripts.databricks_receipts.constants import EXPECTED_COLLATION
from scripts.databricks_receipts.types import Row
from tests.unit.scripts.databricks_results._test_types import RecordTestCase

VERSION: Row = {"result": {"data_array": [["2026.49", "UTC", EXPECTED_COLLATION]]}}
SETTINGS: list[Row] = [
    {"result": {"data_array": [["ANSI_MODE", "true"]]}},
    {"result": {"data_array": [["LEGACY_TIME_PARSER_POLICY", "CORRECTED"]]}},
]
CASE: Row = {
    "source_dialect": "databricks",
    "pinned_parameters": {
        "TIMEZONE": "UTC",
        "ANSI_MODE": True,
        "LEGACY_TIME_PARSER_POLICY": "CORRECTED",
    },
    "case_hash": "example",
    "source_sql": "SELECT NULL AS x",
    "case_reference": "translation/f.toml#q",
}


def inline(test_case: RecordTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Mock:
    client: Mock = Mock()
    monkeypatch.setattr(
        "scripts.databricks_results.main.run.JournalClient", Mock(return_value=client)
    )
    client.require.side_effect = [VERSION, *SETTINGS]
    column: Row = {
        "name": "x",
        "type_name": test_case.kind,
        "type_text": test_case.kind,
        "position": 0,
    }
    client.execute.return_value = {
        "status": {"state": "SUCCEEDED"},
        "statement_id": "statement-one",
        "manifest": {
            "schema": {"columns": [column]},
            "total_row_count": 1,
            "truncated": test_case.truncated,
        },
        "result": {"data_array": [[None]]},
    }
    pending: Path = tmp_path / "example.json"
    pending.write_text(json.dumps(CASE))
    return client
