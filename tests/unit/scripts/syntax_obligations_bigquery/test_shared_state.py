"""BigQuery's tests leave the shared grammar-obligations modules as they found them."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import pytest

from tests.unit.scripts.syntax_obligations_bigquery._test_types import OneProcessTestCase

REPOSITORY: Path = Path(__file__).parents[4]


@pytest.mark.parametrize(
    "test_case",
    (
        OneProcessTestCase(
            description="the shared case tests pass after a BigQuery test that installs BigQuery's readers",
            files=(
                "tests/unit/scripts/syntax_obligations_bigquery/test_class_rules.py",
                "tests/unit/scripts/grammar_obligations/test_cases.py",
            ),
            expected_code=0,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_bigquery_test_that_installs_when_shared_tests_follow_in_its_process_then_they_pass(
    test_case: OneProcessTestCase,
) -> None:
    result: subprocess.CompletedProcess[str] = subprocess.run(
        [
            sys.executable,
            "-m",
            "pytest",
            "-q",
            "-p",
            "no:xdist",
            "-p",
            "no:cacheprovider",
            *test_case.files,
        ],
        cwd=REPOSITORY,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == test_case.expected_code, result.stdout[-2000:]
