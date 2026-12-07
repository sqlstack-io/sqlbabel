"""A receipt carries the checker's /2 engine fields; Cloud-only forms and session settings wait."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from scripts.clickhouse_receipts._helpers.receipts import canonical, digest, receipt
from scripts.clickhouse_receipts._helpers.run import cloud_forms, read_cases, split_cloud
from scripts.clickhouse_receipts.constants import CAPTURE, IMAGE_DIGEST
from scripts.clickhouse_receipts.exceptions import RefereeError
from scripts.clickhouse_receipts.main.run import run_referee
from scripts.clickhouse_receipts.models import Observation
from scripts.clickhouse_receipts.types import Row
from tests.unit.scripts.clickhouse_receipts._test_types import (
    CloudSplitTestCase,
    CompareTestCase,
    ReceiptTestCase,
    SessionTestCase,
)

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


@pytest.mark.parametrize(
    "test_case",
    (
        ReceiptTestCase(
            description="a syntax error carries its code as engine and parse-only code",
            observation=Observation(
                phase="syntax_error",
                basis="formatQuery raised SYNTAX_ERROR (code 62)",
                engine_code="00062",
                parse_only_code="00062",
                message="Code: 62. DB::Exception: Syntax error",
            ),
            expected_outcome="error",
            expected_engine_code="00062",
            expected_parse_only="00062",
        ),
        ReceiptTestCase(
            description="an accepted case carries no code",
            observation=Observation(
                phase="accepted", basis="ran", engine_code=None, parse_only_code=None, message=None
            ),
            expected_outcome="accepted",
            expected_engine_code=None,
            expected_parse_only=None,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_observation_when_receipted_then_the_engine_fields_match_the_checker(
    test_case: ReceiptTestCase,
) -> None:
    row: Row = receipt(case=CASE, observation=test_case.observation, context=CONTEXT)

    assert row["format"] == "sqlquack-syntax-receipt/2"
    assert row["capture_method"] == "execute_autocommit_in_throwaway_database"
    assert (row["engine"], row["engine_version"], row["parser_check"]) == (
        "clickhouse",
        "26.1",
        "whole_text",
    )
    assert row["engine_image_sha256"] == IMAGE_DIGEST.removeprefix("sha256:")
    assert (row["outcome"], row["engine_code"], row["parse_only_sqlstate"], row["sqlstate"]) == (
        test_case.expected_outcome,
        test_case.expected_engine_code,
        test_case.expected_parse_only,
        None,
    )
    assert row["query_id_sha256"] == digest("q1")
    assert "capture_sha256" not in row


@pytest.mark.parametrize(
    "test_case",
    (
        CloudSplitTestCase(
            description="a case with any obligation of a Cloud-only form",
            cloud_toml='[[cloud]]\nform = "ch.security_admin.create.masking-policy"\n',
            cases=(
                {"case_id": "a", "obligations": ["ch.security_admin.create.masking-policy.o001"]},
                {"case_id": "b", "obligations": ["ch.query.select.o001"]},
                {
                    "case_id": "c",
                    "obligations": [
                        "ch.query.select.o002",
                        "ch.security_admin.create.masking-policy.o002",
                    ],
                },
                {"case_id": "d", "obligations": ["ch.security_admin.create.masking-policy-x.o001"]},
            ),
            expected_kept=("b", "d"),
            expected_skipped=("a", "c"),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_cloud_file_when_cases_are_split_then_any_cloud_obligation_skips_a_case(
    tmp_path: Path, test_case: CloudSplitTestCase
) -> None:
    cloud: Path = tmp_path / "cloud.toml"
    cloud.write_text(test_case.cloud_toml)

    kept, skipped = split_cloud(cases=list(test_case.cases), forms=cloud_forms(cloud))

    assert tuple(case["case_id"] for case in kept) == test_case.expected_kept
    assert tuple(case["case_id"] for case in skipped) == test_case.expected_skipped


@pytest.mark.parametrize(
    "test_case",
    (
        CompareTestCase(
            description="the same phase",
            second_phase="accepted",
            expected_exit=0,
            expected_line="1 and 1 receipts; 0 differ",
        ),
        CompareTestCase(
            description="a changed phase",
            second_phase="syntax_error",
            expected_exit=1,
            expected_line="1 and 1 receipts; 1 differ",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_two_runs_when_compared_then_a_changed_phase_differs(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], test_case: CompareTestCase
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
    (tmp_path / "two" / "r.jsonl").write_text(
        json.dumps({**base, "phase": test_case.second_phase}) + "\n"
    )

    exit_code: int = run_referee(["compare", str(tmp_path / "one"), str(tmp_path / "two")])

    assert exit_code == test_case.expected_exit
    assert test_case.expected_line in capsys.readouterr().out


@pytest.mark.parametrize(
    "test_case",
    (
        SessionTestCase(
            description="a query parameter is applied, as the HTTP interface takes it",
            session={"param_p1": "1"},
            expected_refusal=None,
        ),
        SessionTestCase(
            description="any other session setting is refused, since nothing applies it",
            session={"max_threads": "1"},
            expected_refusal="session settings other than query parameters",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_case_session_when_cases_are_read_then_only_query_parameters_pass(
    test_case: SessionTestCase, tmp_path: Path
) -> None:
    path: Path = tmp_path / "cases.jsonl"
    path.write_text(json.dumps({**CASE, "capture": CAPTURE, "session": test_case.session}) + "\n")
    refusal: str | None = None
    try:
        read_cases([path])
    except RefereeError as error:
        refusal = str(error)
    assert (refusal is None) == (test_case.expected_refusal is None), test_case.description
    assert test_case.expected_refusal is None or test_case.expected_refusal in str(refusal)
