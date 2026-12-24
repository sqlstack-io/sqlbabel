"""The protected-change gate's exit code for a pull request's changes and comments."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from scripts.protected_changes.main.check import run_protected_check
from tests.unit.scripts.protected_changes._test_types import GateTestCase

REPOSITORY: Path = Path(__file__).resolve().parents[4]
HEAD: str = "8ab6f40c03c6606fb7663a6cc1026428977a22cc"


@pytest.mark.parametrize(
    "test_case",
    (
        GateTestCase(
            "a protected change approved at the head",
            ("evidence.toml", "crates/sqlbabel-convert/src/lib.rs"),
            (f"Approved at {HEAD}.",),
            0,
        ),
        GateTestCase(
            "a protected change approved only at an earlier head",
            ("fensu.toml",),
            ("Approved at cd68f8597a1b2c3d4e5f60718293a4b5c6d7e8f9.",),
            1,
        ),
        GateTestCase(
            "an unprotected change without any approval",
            ("crates/sqlbabel-convert/src/lib.rs",),
            (),
            0,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_pull_request_when_gating_then_protected_changes_need_the_head_approved(
    test_case: GateTestCase, tmp_path: Path
) -> None:
    changed: Path = tmp_path / "changed.txt"
    comments: Path = tmp_path / "comments.jsonl"
    changed.write_text("\n".join(test_case.changed) + "\n", encoding="utf-8")
    comments.write_text(
        "".join(json.dumps(body) + "\n" for body in test_case.comments), encoding="utf-8"
    )
    exit_code: int = run_protected_check(
        [
            "--changed-files",
            str(changed),
            "--comments",
            str(comments),
            "--head",
            HEAD,
            "--repository",
            str(REPOSITORY),
        ]
    )
    assert exit_code == test_case.expected_exit, test_case.description
