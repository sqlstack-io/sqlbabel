"""BigQuery's tests leave the shared grammar-obligations modules as they found them."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import pytest

from scripts.grammar_obligations._helpers.shared_state import restored_shared_state
from scripts.syntax_obligations_bigquery._helpers.adapt import install
from tests.unit.scripts.syntax_obligations_bigquery._test_types import (
    OneProcessTestCase,
    RestoredStateTestCase,
)
from tests.unit.scripts.syntax_obligations_bigquery.helpers import ROOT, shared_snapshot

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


@pytest.mark.parametrize(
    "test_case",
    (
        RestoredStateTestCase(
            description="every shared name and family style is as it was after BigQuery installs inside the guard",
            expected_same={
                "scripts.grammar_obligations.constants": True,
                "scripts.grammar_obligations._helpers.grammar": True,
                "scripts.grammar_obligations._helpers.obligations": True,
                "FAMILY_STYLES": True,
            },
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_bigquery_installed_inside_the_guard_when_it_exits_then_the_shared_modules_are_unchanged(
    test_case: RestoredStateTestCase,
) -> None:
    before: dict[str, dict[str, object]] = shared_snapshot()

    with restored_shared_state():
        install(ROOT)
    after: dict[str, dict[str, object]] = shared_snapshot()

    assert {name: after[name] == before[name] for name in before} == test_case.expected_same
