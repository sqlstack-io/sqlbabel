"""A receipt carries the checker's /2 engine fields, and Cloud-only forms are left for later."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from scripts.clickhouse_receipts._helpers.receipts import canonical, digest, receipt
from scripts.clickhouse_receipts._helpers.run import cloud_forms, split_cloud
from scripts.clickhouse_receipts.constants import IMAGE_DIGEST
from scripts.clickhouse_receipts.main.run import run_referee
from scripts.clickhouse_receipts.models import Observation
from scripts.clickhouse_receipts.types import Row

CASE: Row = {
    "case_id": "ch.query.select.k1",
    "sql_sha256": digest("SELEC 1"),
    "setup_sha256": digest(canonical([])),
    "session_sha256": digest(canonical({})),
    "session": {},
}
CONTEXT: Row = {
    "run_id": "clickhouse-26.1.12.23-20261129T000000Z",
    "query_id": "q1",
    "image_digest": IMAGE_DIGEST,
    "recorded_at": "2026-11-29T00:00:00+00:00",
    "raw_record_sha256": digest("raw"),
    "run_audit_sha256": digest("audit"),
    "packet_sha256": digest("packet"),
}


def test_given_a_syntax_error_when_receipted_then_the_engine_fields_match_the_checker() -> None:
    observation: Observation = Observation(
        phase="syntax_error",
        basis="formatQuery raised SYNTAX_ERROR (code 62)",
        engine_code="00062",
        parse_only_code="00062",
        message="Code: 62. DB::Exception: Syntax error",
    )

    row: Row = receipt(case=CASE, observation=observation, context=CONTEXT)

    assert row["format"] == "sqlquack-syntax-receipt/2"
    assert row["capture_method"] == "execute_autocommit_in_throwaway_database"
    assert (row["engine"], row["engine_version"], row["parser_check"]) == (
        "clickhouse",
        "26.1",
        "whole_text",
    )
    assert row["engine_image_sha256"] == IMAGE_DIGEST.removeprefix("sha256:")
    assert (row["outcome"], row["engine_code"], row["parse_only_sqlstate"], row["sqlstate"]) == (
        "error",
        "00062",
        "00062",
        None,
    )
    assert row["query_id_sha256"] == digest("q1")
    assert "capture_sha256" not in row


def test_given_an_accepted_case_when_receipted_then_it_carries_no_code() -> None:
    observation: Observation = Observation(
        phase="accepted", basis="ran", engine_code=None, parse_only_code=None, message=None
    )

    row: Row = receipt(case=CASE, observation=observation, context=CONTEXT)

    assert (row["outcome"], row["engine_code"], row["parse_only_sqlstate"]) == (
        "accepted",
        None,
        None,
    )


def test_given_a_cloud_file_when_cases_are_split_then_any_cloud_obligation_skips_a_case(
    tmp_path: Path,
) -> None:
    cloud: Path = tmp_path / "cloud.toml"
    cloud.write_text('[[cloud]]\nform = "ch.security_admin.create.masking-policy"\n')
    cases: list[Row] = [
        {"case_id": "a", "obligations": ["ch.security_admin.create.masking-policy.o001"]},
        {"case_id": "b", "obligations": ["ch.query.select.o001"]},
        {
            "case_id": "c",
            "obligations": ["ch.query.select.o002", "ch.security_admin.create.masking-policy.o002"],
        },
        {"case_id": "d", "obligations": ["ch.security_admin.create.masking-policy-x.o001"]},
    ]

    kept, skipped = split_cloud(cases=cases, forms=cloud_forms(cloud))

    assert [case["case_id"] for case in kept] == ["b", "d"]
    assert [case["case_id"] for case in skipped] == ["a", "c"]


@pytest.mark.parametrize(
    ("second_phase", "expected_exit", "expected_line"),
    [
        ("accepted", 0, "1 and 1 receipts; 0 differ"),
        ("syntax_error", 1, "1 and 1 receipts; 1 differ"),
    ],
)
def test_given_two_runs_when_compared_then_a_changed_phase_differs(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    second_phase: str,
    expected_exit: int,
    expected_line: str,
) -> None:
    base: Row = {
        "case_id": "c1",
        "phase": "accepted",
        "engine_code": None,
        "parse_only_sqlstate": None,
        "capture_method": "execute_autocommit_in_throwaway_database",
    }
    (tmp_path / "one").mkdir()
    (tmp_path / "two").mkdir()
    (tmp_path / "one" / "r.jsonl").write_text(json.dumps(base) + "\n")
    (tmp_path / "two" / "r.jsonl").write_text(json.dumps({**base, "phase": second_phase}) + "\n")

    exit_code: int = run_referee(["compare", str(tmp_path / "one"), str(tmp_path / "two")])

    assert exit_code == expected_exit
    assert expected_line in capsys.readouterr().out
