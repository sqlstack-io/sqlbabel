"""Check the public journal command without a warehouse."""

import json
from pathlib import Path
from unittest.mock import Mock

import pytest

from scripts.databricks_receipts._helpers.receipts import digest
from scripts.databricks_receipts.exceptions import RefereeError
from scripts.databricks_receipts.types import Row
from scripts.record_databricks_results import main
from tests.unit.scripts.databricks_results._test_types import (
    EffectTestCase,
    RecordTestCase,
    ScopeTestCase,
)
from tests.unit.scripts.databricks_results.helpers import CASE, SETTINGS, VERSION, inline


@pytest.mark.parametrize(
    "test_case",
    [
        RecordTestCase("a partial response", "INT", True, "Incomplete"),
        RecordTestCase("a NULL temporal cell", "TIMESTAMP", False, "Arrow"),
    ],
    ids=lambda case: case.description,
)
def test_given_a_lossy_result_when_recording_then_no_answer_is_written(
    test_case: RecordTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    inline(test_case, tmp_path, monkeypatch)
    journal: Path = tmp_path / "journal.jsonl"
    args: list[str] = ["--journal", str(journal), str(tmp_path / "example.json")]
    with pytest.raises(RefereeError, match=test_case.expected_error):
        main(args)
    assert not journal.read_text()


@pytest.mark.parametrize(
    "test_case",
    [RecordTestCase("a complete inline response", "INT", False, None, [[None]])],
    ids=lambda case: case.description,
)
def test_given_an_inline_result_when_recording_then_the_answer_is_written_once(
    test_case: RecordTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    client: Mock = inline(test_case, tmp_path, monkeypatch)
    journal: Path = tmp_path / "journal.jsonl"
    args: list[str] = ["--journal", str(journal), str(tmp_path / "example.json")]
    assert main(args) == 0
    answer: Row = json.loads(journal.read_text())
    assert answer["rows"] == test_case.expected_rows
    assert answer["statement_id_sha256"] == digest("statement-one")
    assert answer["sql_sha256"] == digest(str(CASE["source_sql"]))
    assert "position" not in journal.read_text()
    with pytest.raises(FileExistsError):
        main(args)
    client.execute.assert_called_once_with(sql=CASE["source_sql"], schema=None)


@pytest.mark.parametrize(
    "test_case",
    [
        EffectTestCase(
            "a successful delete", {"state": "SUCCEEDED", "command": "DELETE"}, "SUCCEEDED"
        ),
        EffectTestCase(
            "an error still needs both probes",
            {
                "state": "FAILED",
                "error": {
                    "message": "[INVALID_ARGUMENT] bad value SQLSTATE: 22023",
                    "sqlstate": "22023",
                    "error_code": None,
                },
            },
            "FAILED",
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_an_effect_when_recording_then_both_probes_share_one_disposable_schema(
    test_case: EffectTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    client: Mock = Mock()
    monkeypatch.setattr("scripts.databricks_results.main.run.Client", Mock(return_value=client))
    probe: Row = {
        "manifest": {
            "schema": {"columns": [{"name": "x", "type_name": "INT", "type_text": "INT"}]},
            "total_row_count": 0,
        }
    }
    client.require.side_effect = [VERSION, SETTINGS, {}, {}, probe, probe, {}]
    client.execute.return_value = {
        "statement_id": "statement-two",
        "status": {
            "state": test_case.expected_state,
            "error": {"message": "[INVALID_ARGUMENT] bad value SQLSTATE: 22023"},
        },
    }
    sql: str = "DELETE FROM items WHERE x = 2"
    pending: Path = tmp_path / "example.json"
    pending.write_text(
        json.dumps(
            {
                **CASE,
                "setup": ["CREATE TABLE items (x INT)"],
                "source_sql": sql,
                "effect": {"statements": [sql], "probes": ["SELECT x FROM items"]},
            }
        )
    )
    journal: Path = tmp_path / "journal.jsonl"
    assert main(["--journal", str(journal), str(pending)]) == 0
    effect: Row = json.loads(journal.read_text())["effect"]
    assert effect["before"] == effect["after"]
    assert effect["statements"] == [test_case.expected]
    schema: str = client.execute.call_args.kwargs["schema"]
    assert all(call.kwargs["schema"] == schema for call in client.require.call_args_list[3:6])
    assert client.require.call_args.kwargs["sql"].endswith(f".{schema} CASCADE")


@pytest.mark.parametrize(
    "test_case",
    [
        ScopeTestCase("another schema", "DELETE FROM items . elsewhere", "local table"),
        ScopeTestCase(
            "a second statement", "UPDATE items SET x = 2; DROP TABLE items", "local table"
        ),
        ScopeTestCase(
            "a table outside setup", "INSERT INTO other VALUES (1)", "created by this case"
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_an_out_of_scope_write_when_recording_then_no_session_starts(
    test_case: ScopeTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    client: Mock = Mock()
    monkeypatch.setattr("scripts.databricks_results.main.run.Client", client)
    pending: Path = tmp_path / "example.json"
    pending.write_text(
        json.dumps(
            {
                **CASE,
                "setup": ["CREATE TABLE items (x INT)"],
                "source_sql": test_case.sql,
                "effect": {"statements": [test_case.sql], "probes": ["SELECT x FROM items"]},
            }
        )
    )
    with pytest.raises(RefereeError, match=test_case.expected_error):
        main(["--journal", str(tmp_path / "journal.jsonl"), str(pending)])
    client.assert_not_called()
