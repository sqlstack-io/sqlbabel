"""The build's --check fails on an evidence case file that differs from the build or that it never writes."""

from __future__ import annotations

from pathlib import Path

import pytest

from scripts.syntax_obligations_postgres.main.build import run_build
from tests.unit.scripts.syntax_obligations_postgres._test_types import EvidenceCheckTestCase
from tests.unit.scripts.syntax_obligations_postgres.helpers import root_with_evidence


@pytest.mark.parametrize(
    "test_case",
    (
        EvidenceCheckTestCase(
            description="one evidence case with its expectation edited, and a stray cases file",
            edited="cases/dml.jsonl",
            old='"expect":"accept"',
            new='"expect":"reject"',
            stray="cases/stray.jsonl",
            expected_code=1,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_edited_and_stray_evidence_files_when_checking_then_only_those_fail(
    test_case: EvidenceCheckTestCase, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root, evidence = root_with_evidence(tmp_path)
    edited: Path = evidence / test_case.edited
    edited.write_text(edited.read_text().replace(test_case.old, test_case.new, 1))
    stray: Path = evidence / test_case.stray
    stray.write_text("{}\n")
    before: str = edited.read_text()
    capsys.readouterr()

    code: int = run_build(
        [
            "--root",
            str(root),
            "--focus",
            str(root / "focus.toml"),
            "--evidence",
            str(evidence),
            "--check",
        ]
    )

    assert (code, capsys.readouterr().err.splitlines()) == (
        test_case.expected_code,
        [
            f"stale: {edited} is missing, differs, or is not written by the build",
            f"stale: {stray} is missing, differs, or is not written by the build",
        ],
    )
    assert edited.read_text() == before
    assert not (root / "cases").exists()
