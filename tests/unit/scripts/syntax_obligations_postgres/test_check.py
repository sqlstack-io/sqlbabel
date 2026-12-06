"""The build's --check fails on an evidence case file that differs from the build or that it never writes."""

from __future__ import annotations

from pathlib import Path

import pytest

from scripts.syntax_obligations_postgres.main.build import run_build
from tests.unit.scripts.syntax_obligations_postgres.helpers import root_with_evidence


def test_given_one_edited_and_one_stray_evidence_file_when_checking_then_only_those_fail(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root, evidence = root_with_evidence(tmp_path)
    edited: Path = evidence / "cases" / "dml.jsonl"
    edited.write_text(edited.read_text().replace('"expect":"accept"', '"expect":"reject"', 1))
    stray: Path = evidence / "cases" / "stray.jsonl"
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
        1,
        [
            f"stale: {edited} is missing, differs, or is not written by the build",
            f"stale: {stray} is missing, differs, or is not written by the build",
        ],
    )
    assert edited.read_text() == before
    assert not (root / "cases").exists()
