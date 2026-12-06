"""The build's --check fails when a committed obligation or evidence case differs from the build."""

from __future__ import annotations

import shutil
from pathlib import Path

import pytest

from scripts.syntax_obligations_bigquery._helpers.root import plan, write_root
from scripts.syntax_obligations_bigquery.main.build import run_build
from tests.unit.scripts.syntax_obligations_bigquery._test_types import CheckTestCase
from tests.unit.scripts.syntax_obligations_bigquery.helpers import FAMILY, small_root


@pytest.mark.parametrize(
    "test_case",
    (
        CheckTestCase(
            description="committed files as the build writes them",
            relative=f"cases/{FAMILY}.jsonl",
            old="",
            new="",
            expected_code=0,
            expected_stale=0,
        ),
        CheckTestCase(
            description="one evidence case with its expectation edited",
            relative=f"cases/{FAMILY}.jsonl",
            old='"expect":"reject"',
            new='"expect":"accept"',
            expected_code=1,
            expected_stale=1,
        ),
        CheckTestCase(
            description="one evidence case given a stage the receipts do not settle",
            relative=f"cases/{FAMILY}.jsonl",
            old='"expect":"accept",',
            new='"expect":"accept","stage":"semantic",',
            expected_code=1,
            expected_stale=1,
        ),
        CheckTestCase(
            description="a cases file of no family in the evidence",
            relative="cases/stray.jsonl",
            old="",
            new="{}",
            expected_code=1,
            expected_stale=1,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_evidence_published_apart_when_checking_then_only_a_stale_file_fails(
    test_case: CheckTestCase, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root: Path = small_root(directory=tmp_path, limits="", retired="")
    write_root(root=root, planned=plan(root))
    evidence: Path = tmp_path / "evidence"
    evidence.mkdir()
    shutil.move(root / "cases", evidence / "cases")
    path: Path = evidence / test_case.relative
    path.touch()
    edited: str = path.read_text().replace(test_case.old, test_case.new, 1) or test_case.new
    path.write_text(edited)
    capsys.readouterr()

    code: int = run_build(["--root", str(root), "--evidence", str(evidence), "--check"])

    assert (code, capsys.readouterr().err.count("stale: ")) == (
        test_case.expected_code,
        test_case.expected_stale,
    )
    assert path.read_text() == edited
