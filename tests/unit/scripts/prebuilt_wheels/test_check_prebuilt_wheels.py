import subprocess
from pathlib import Path

import pytest

from tests.unit.scripts.prebuilt_wheels._test_types import PrebuiltWheelsTestCase
from tests.unit.scripts.prebuilt_wheels.helpers import check_release, rebuild_paths


@pytest.mark.parametrize(
    "test_case",
    [
        PrebuiltWheelsTestCase(
            description="the release commit has the built commit's tree",
            changes=(),
            deletions=(),
            moves=(),
            expected_return_code=0,
            expected_rebuild_paths=(),
        ),
        PrebuiltWheelsTestCase(
            description="only coverage records, Rust integration tests and Python tests differ",
            changes=(
                ("coverage/syntax-duckdb/baseline.json", '{"forms": 1}\n'),
                ("coverage/syntax-clickhouse/reviews/functions.toml", "[[review]]\n"),
                ("crates/sqlbabel-parse/tests/test_parse.rs", "#[test]\nfn parse_again() {}\n"),
            ),
            deletions=("tests/unit/test_cli.py",),
            moves=(),
            expected_return_code=0,
            expected_rebuild_paths=(),
        ),
        PrebuiltWheelsTestCase(
            description="a crate's source differs",
            changes=(("crates/sqlbabel-parse/src/lib.rs", "pub fn parse() -> u8 { 1 }\n"),),
            deletions=(),
            moves=(),
            expected_return_code=1,
            expected_rebuild_paths=("crates/sqlbabel-parse/src/lib.rs",),
        ),
        PrebuiltWheelsTestCase(
            description="a crate source file under a coverage folder differs",
            changes=(
                (
                    "crates/sqlbabel-evidence/src/coverage/constants.rs",
                    'pub const DIR: &str = "y";\n',
                ),
            ),
            deletions=(),
            moves=(),
            expected_return_code=1,
            expected_rebuild_paths=("crates/sqlbabel-evidence/src/coverage/constants.rs",),
        ),
        PrebuiltWheelsTestCase(
            description="the Python package differs",
            changes=(("python/src/sqlbabel/__init__.py", "VERSION = '2'\n"),),
            deletions=(),
            moves=(),
            expected_return_code=1,
            expected_rebuild_paths=("python/src/sqlbabel/__init__.py",),
        ),
        PrebuiltWheelsTestCase(
            description="the build and publish workflows differ",
            changes=(
                (".github/workflows/build-distributions.yml", "name: Build Wheels\n"),
                (".github/workflows/publish.yml", "name: Publish now\n"),
            ),
            deletions=(),
            moves=(),
            expected_return_code=1,
            expected_rebuild_paths=(
                ".github/workflows/build-distributions.yml",
                ".github/workflows/publish.yml",
            ),
        ),
        PrebuiltWheelsTestCase(
            description="coverage records and a crate's source differ together",
            changes=(
                ("coverage/syntax-duckdb/baseline.json", '{"forms": 2}\n'),
                ("crates/sqlbabel-parse/src/lib.rs", "pub fn parse() -> u8 { 2 }\n"),
            ),
            deletions=(),
            moves=(),
            expected_return_code=1,
            expected_rebuild_paths=("crates/sqlbabel-parse/src/lib.rs",),
        ),
        PrebuiltWheelsTestCase(
            description="a crate's source file moves into its tests",
            changes=(),
            deletions=(),
            moves=(("crates/sqlbabel-parse/src/lib.rs", "crates/sqlbabel-parse/tests/lib.rs"),),
            expected_return_code=1,
            expected_rebuild_paths=("crates/sqlbabel-parse/src/lib.rs",),
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_release_commit_when_checking_prebuilt_wheels_then_only_paths_outside_wheels_allow_reuse(
    tmp_path: Path, test_case: PrebuiltWheelsTestCase
) -> None:
    # Given / When
    result: subprocess.CompletedProcess[str] = check_release(tmp_path, test_case)

    # Then
    assert result.returncode == test_case.expected_return_code, result.stdout + result.stderr
    assert rebuild_paths(result.stdout) == list(test_case.expected_rebuild_paths)
