"""Check the public journal command without a warehouse."""

import json
import urllib.error
from email.message import Message
from pathlib import Path
from unittest.mock import Mock

import pytest

from scripts.databricks_receipts._helpers.receipts import digest
from scripts.databricks_receipts.exceptions import RefereeError, ReplyLost
from scripts.databricks_receipts.types import Row
from scripts.databricks_results.classes.client import JournalClient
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
    monkeypatch.setitem(
        CASE,
        "source_sql",
        "WITH t AS (SELECT * FROM VALUES (1, CAST(NULL AS INT)), (2, NULL) AS v(id, x)) "
        "SELECT MAX(x) AS x FROM t",
    )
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
    assert [call.kwargs["sql"] for call in client.require.call_args_list[1:]] == [
        "SET ANSI_MODE",
        "SET LEGACY_TIME_PARSER_POLICY",
    ]
    client.execute.assert_called_once_with(sql=CASE["source_sql"], schema=None)


@pytest.mark.parametrize(
    "test_case",
    [
        EffectTestCase(
            "a successful delete",
            {"state": "SUCCEEDED", "command": "DELETE"},
            "SUCCEEDED",
            {"column_count": 0},
        ),
        EffectTestCase(
            "a table copy declares a count column but returns no count",
            {"state": "SUCCEEDED", "command": "CREATE"},
            "SUCCEEDED",
            {"columns": [{"name": "num_affected_rows"}]},
            "CREATE TABLE extra AS SELECT 1 AS x",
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
            {"column_count": 0},
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_an_effect_when_recording_then_both_probes_share_one_disposable_schema(
    test_case: EffectTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    client: Mock = Mock()
    monkeypatch.setattr(
        "scripts.databricks_results.main.run.JournalClient", Mock(return_value=client)
    )
    probe: Row = {
        "manifest": {
            "schema": {"columns": [{"name": "x", "type_name": "INT", "type_text": "INT"}]},
            "total_row_count": 0,
        }
    }
    client.require.side_effect = [VERSION, *SETTINGS, {}, {}, probe, probe, {}]
    client.execute.return_value = {
        "statement_id": "statement-two",
        "manifest": {
            "schema": test_case.schema,
            "total_row_count": 0,
        },
        "status": {
            "state": test_case.expected_state,
            "error": {"message": "[INVALID_ARGUMENT] bad value SQLSTATE: 22023"},
        },
    }
    sql: str = test_case.sql
    pending: Path = tmp_path / "example.json"
    pending.write_text(
        json.dumps(
            {
                **CASE,
                "setup": ["CREATE TABLE items (x INT)"],
                "source_sql": sql,
                "effect": {"statements": [sql], "probes": ["SELECT * FROM items"]},
            }
        )
    )
    journal: Path = tmp_path / "journal.jsonl"
    assert main(["--journal", str(journal), str(pending)]) == 0
    effect: Row = json.loads(journal.read_text())["effect"]
    assert effect["before"] == effect["after"]
    assert effect["statements"] == [test_case.expected]
    schema: str = client.execute.call_args.kwargs["schema"]
    assert all(call.kwargs["schema"] == schema for call in client.require.call_args_list[4:7])
    assert client.require.call_args.kwargs["sql"].endswith(f".{schema} CASCADE")


@pytest.mark.parametrize(
    "test_case",
    [
        ScopeTestCase("another schema", "DELETE FROM items . elsewhere", "local table"),
        ScopeTestCase(
            "other MERGE source",
            "MERGE INTO items USING other ON true WHEN MATCHED THEN DELETE",
            "case-local MERGE",
        ),
        ScopeTestCase(
            "other INSERT source", "INSERT INTO items SELECT * FROM other", "Unexpected relation"
        ),
        ScopeTestCase(
            "external probe",
            "DELETE FROM items WHERE x=1",
            "case-local probe",
            "SELECT * FROM other",
        ),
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
    monkeypatch.setattr("scripts.databricks_results.main.run.JournalClient", client)
    pending: Path = tmp_path / "example.json"
    pending.write_text(
        json.dumps(
            {
                **CASE,
                "setup": ["CREATE TABLE items (x INT)"],
                "source_sql": test_case.sql,
                "effect": {"statements": [test_case.sql], "probes": [test_case.probe]},
            }
        )
    )
    with pytest.raises(RefereeError, match=test_case.expected_error):
        main(["--journal", str(tmp_path / "journal.jsonl"), str(pending)])
    client.assert_not_called()


@pytest.mark.parametrize(
    "test_case",
    [
        ScopeTestCase("qualified read", "SELECT id FROM other_schema.orders", "inline"),
        ScopeTestCase("nested read", "SELECT (SELECT id FROM orders)", "inline"),
        ScopeTestCase(
            "a second relation after the inline alias",
            "WITH t AS (SELECT * FROM VALUES (1) AS v(id), other_schema.orders AS o) "
            "SELECT count(*) FROM t",
            "inline",
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_an_external_query_when_recording_then_no_session_starts(
    test_case: ScopeTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    client: Mock = Mock()
    monkeypatch.setattr("scripts.databricks_results.main.run.JournalClient", client)
    pending: Path = tmp_path / "example.json"
    pending.write_text(json.dumps({**CASE, "source_sql": test_case.sql}))
    with pytest.raises(RefereeError, match=test_case.expected_error):
        main(["--journal", str(tmp_path / "journal.jsonl"), str(pending)])
    client.assert_not_called()


@pytest.mark.parametrize(
    "test_case",
    [ScopeTestCase("ambiguous insert", "INSERT INTO items VALUES (1)", "outcome unknown")],
    ids=lambda case: case.description,
)
def test_given_an_ambiguous_submission_when_recording_then_no_statement_is_replayed(
    test_case: ScopeTestCase, monkeypatch: pytest.MonkeyPatch
) -> None:
    url: str = "https://example.com"
    monkeypatch.setenv("DATABRICKS_HOST", url)
    monkeypatch.setenv("DATABRICKS_WAREHOUSE_ID", "example")
    monkeypatch.setattr(JournalClient, "token", Mock(return_value="unused"))
    transport: Mock = Mock(
        side_effect=[
            urllib.error.HTTPError(url, 503, "unavailable", Message(), None),
            b'{"status":{"state":"SUCCEEDED"}}',
        ]
    )
    monkeypatch.setattr("scripts.databricks_receipts.classes.client.exchange", transport)
    with pytest.raises(ReplyLost, match=test_case.expected_error):
        JournalClient().execute(sql=test_case.sql, schema="example")
    transport.assert_called_once()
