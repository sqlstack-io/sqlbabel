"""Comparing two runs, each a receipt file or a directory of one run's receipt files per batch."""

from __future__ import annotations

from pathlib import Path

import pytest

from scripts.databricks_receipts.exceptions import RefereeError
from scripts.databricks_receipts.main.run import run_referee
from tests.unit.scripts.databricks_receipts._test_types import CompareTestCase, ReleaseTestCase
from tests.unit.scripts.databricks_receipts.helpers import write_run


@pytest.mark.parametrize(
    "test_case",
    [
        CompareTestCase(
            description="same phases",
            second_phase="semantic_error",
            expected_exit=0,
            expected_line="3 and 3 receipts; 0 differ",
        ),
        CompareTestCase(
            description="one phase differs",
            second_phase="syntax_error",
            expected_exit=1,
            expected_line="3 and 3 receipts; 1 differ",
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_two_run_directories_when_compared_then_every_batch_file_is_read(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], test_case: CompareTestCase
) -> None:
    write_run(
        tmp_path / "out",
        {"a": [("c1", "accepted"), ("c2", "syntax_error")], "b": [("c3", "semantic_error")]},
    )
    write_run(
        tmp_path / "rep",
        {"x": [("c3", test_case.second_phase)], "y": [("c2", "syntax_error"), ("c1", "accepted")]},
    )

    exit_code: int = run_referee(["compare", str(tmp_path / "out"), str(tmp_path / "rep")])

    assert exit_code == test_case.expected_exit
    assert test_case.expected_line in capsys.readouterr().out


@pytest.mark.parametrize(
    "test_case",
    (
        ReleaseTestCase(
            description="different releases", release="2026.49", expected_version="2026.48"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_two_releases_when_compared_then_even_duplicate_cases_are_checked(
    test_case: ReleaseTestCase,
    tmp_path: Path,
) -> None:
    out: Path = tmp_path / "out"
    write_run(out, {"a": [("c1", "accepted")], "b": [("c1", "accepted")]})
    first: Path = out / "a.jsonl"
    second: Path = out / "b.jsonl"
    first.write_text(first.read_text().replace(test_case.expected_version, test_case.release))

    for source in (first, out):
        with pytest.raises(RefereeError, match="different or missing Databricks releases"):
            run_referee(["compare", str(source), str(second)])
