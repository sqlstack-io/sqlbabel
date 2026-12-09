"""The `sqlbabel-record` command."""

from __future__ import annotations

from pathlib import Path

import pytest

from sqlbabel_record.cli.main._run_recorder import main
from tests.unit.recorder.src.sqlbabel_record.cli._test_types import CommandTestCase
from tests.unit.recorder.src.sqlbabel_record.pending.helpers import CASE_HASH, PENDING_FILE


@pytest.mark.parametrize(
    "test_case",
    (
        CommandTestCase(
            description="a pending case with setup is refused before connecting",
            pending_text=PENDING_FILE.replace(
                '"format": 1,', '"format": 1, "setup": ["CREATE TABLE t (c NUMBER)"],', 1
            ),
            arguments=(),
            expected_status=1,
            expected_message="1 pending cases have setup, which this command does not record",
        ),
        CommandTestCase(
            description="a pending case without setup is listed on a dry run",
            pending_text=PENDING_FILE,
            arguments=("--dry-run",),
            expected_status=0,
            expected_message="1 pending cases in",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_pending_cases_when_the_command_records_then_setup_cases_are_refused(
    test_case: CommandTestCase, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    pending: Path = tmp_path / "pending"
    pending.mkdir()
    (pending / f"{CASE_HASH}.json").write_text(test_case.pending_text, encoding="utf-8")

    status: int = main(
        ["--pending", str(pending), "--results", str(tmp_path / "results"), *test_case.arguments]
    )

    assert status == test_case.expected_status
    assert test_case.expected_message in capsys.readouterr().err
