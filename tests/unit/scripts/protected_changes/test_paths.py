"""Which changed files the repository's protected patterns cover."""

from __future__ import annotations

import subprocess
import tomllib
from pathlib import Path

import pytest

from scripts.protected_changes._helpers.paths import protected
from scripts.protected_changes.constants import PATHS_KEY, PROTECTED_PATHS_FILE
from tests.unit.scripts.protected_changes._test_types import PatternTestCase, ProtectedTestCase

REPOSITORY: Path = Path(__file__).resolve().parents[4]
PATTERNS: tuple[str, ...] = tuple(
    tomllib.loads((REPOSITORY / PROTECTED_PATHS_FILE).read_text())[PATHS_KEY]
)


@pytest.mark.parametrize(
    "test_case",
    (
        PatternTestCase("current list", PATTERNS, True),
        PatternTestCase("unmatched wildcard", ("scripts/missing/*",), False),
    ),
    ids=lambda case: case.description,
)
def test_given_protected_patterns_when_checked_then_each_matches_a_tracked_file(
    test_case: PatternTestCase,
) -> None:
    tracked: tuple[str, ...] = tuple(
        subprocess.check_output(["git", "ls-files"], cwd=REPOSITORY, text=True).splitlines()
    )
    for pattern in test_case.patterns:
        matches: tuple[str, ...] = protected(changed=tracked, patterns=(pattern,))
        assert any((REPOSITORY / path).is_file() for path in matches) is test_case.expected_match, (
            pattern
        )


SCORING: tuple[str, ...] = (
    "scripts/compatibility/_helpers/compose.py",
    "scripts/compatibility/_helpers/inputs.py",
    "scripts/compatibility/_helpers/route_forms.py",
    "scripts/compatibility/constants.py",
)


@pytest.mark.parametrize(
    "test_case",
    (
        ProtectedTestCase("route scoring", SCORING, SCORING),
        ProtectedTestCase(
            "declared refusals at any depth and policy pairs",
            (
                "coverage/translation-duckdb/clickhouse/declared-refusals.toml",
                "crates/sqlbabel-policy/policy-duckdb-clickhouse.toml",
                "crates/sqlbabel-convert/src/lib.rs",
            ),
            (
                "coverage/translation-duckdb/clickhouse/declared-refusals.toml",
                "crates/sqlbabel-policy/policy-duckdb-clickhouse.toml",
            ),
        ),
        ProtectedTestCase(
            "sign-offs, fensu exceptions and the list itself",
            (
                "coverage/translation-databricks/unsigned-signoffs.toml",
                "fensu.toml",
                "coverage/protected-paths.toml",
            ),
            (
                "coverage/protected-paths.toml",
                "coverage/translation-databricks/unsigned-signoffs.toml",
                "fensu.toml",
            ),
        ),
        ProtectedTestCase(
            "the gate's own workflow and checker",
            (
                ".github/workflows/pull-request-metadata.yml",
                "scripts/protected_changes/_helpers/approval.py",
                ".github/workflows/ci.yml",
            ),
            (
                ".github/workflows/pull-request-metadata.yml",
                "scripts/protected_changes/_helpers/approval.py",
            ),
        ),
        ProtectedTestCase(
            "the step prover and proof checker, not a writer's lowerings",
            (
                "crates/sqlbabel-evidence/src/steps/main/sealed.rs",
                "scripts/step_proofs/main/run.py",
                "crates/sqlbabel/src/cli/_helpers/verify_command.rs",
                "crates/sqlbabel/examples/route_setup.rs",
                "crates/sqlbabel-convert/src/duckdb/conversion/_helpers/queries/clickhouse_steps.rs",
            ),
            (
                "crates/sqlbabel-evidence/src/steps/main/sealed.rs",
                "crates/sqlbabel/examples/route_setup.rs",
                "crates/sqlbabel/src/cli/_helpers/verify_command.rs",
                "scripts/step_proofs/main/run.py",
            ),
        ),
        ProtectedTestCase(
            "results baselines and the policy crate's manifest are not protected",
            (
                "coverage/translation-duckdb/results-baseline.json",
                "crates/sqlbabel-policy/Cargo.toml",
            ),
            (),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_changed_paths_when_detecting_then_lists_the_protected_ones(
    test_case: ProtectedTestCase,
) -> None:
    found: tuple[str, ...] = protected(changed=test_case.changed, patterns=PATTERNS)
    assert found == test_case.expected_paths, test_case.description
