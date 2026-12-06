"""BigQuery's tests leave the shared grammar-obligations modules as they found them."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

REPOSITORY: Path = Path(__file__).parents[4]
IN_ONE_PROCESS: tuple[str, ...] = (
    "tests/unit/scripts/syntax_obligations_bigquery/test_class_rules.py",
    "tests/unit/scripts/grammar_obligations/test_cases.py",
)


def test_given_a_bigquery_test_that_installs_when_shared_tests_follow_in_its_process_then_they_pass() -> (
    None
):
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
            *IN_ONE_PROCESS,
        ],
        cwd=REPOSITORY,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 0, result.stdout[-2000:]
