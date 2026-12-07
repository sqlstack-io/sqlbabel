"""A throwaway Git repository with a built commit and a release commit, checked for wheel reuse."""

import subprocess
from pathlib import Path

from tests.unit.scripts.prebuilt_wheels._test_types import PrebuiltWheelsTestCase

_SCRIPT: Path = (
    Path(__file__).resolve().parents[4] / "scripts" / "prebuilt_wheels" / "check_prebuilt_wheels.sh"
)
_REBUILD_HEADING: str = "These can change the wheels, so they must be built again:"
# The files of the commit Release Distributions built.
_BUILT_FILES: tuple[tuple[str, str], ...] = (
    ("crates/sqlbabel-parse/src/lib.rs", "pub fn parse() {}\n"),
    ("crates/sqlbabel-parse/tests/test_parse.rs", "#[test]\nfn parse() {}\n"),
    ("crates/sqlbabel-evidence/src/coverage/constants.rs", 'pub const DIR: &str = "x";\n'),
    ("python/src/sqlbabel/__init__.py", "VERSION = '1'\n"),
    ("tests/unit/test_cli.py", "def test_cli(): ...\n"),
    ("coverage/syntax-duckdb/baseline.json", "{}\n"),
    ("coverage/syntax-duckdb/reviews/ddl.toml", "[[review]]\n"),
    (".github/workflows/build-distributions.yml", "name: Build Distributions\n"),
    (".github/workflows/publish.yml", "name: Publish\n"),
)


def _git(repo: Path, *args: str) -> str:
    identity: tuple[str, ...] = ("-c", "user.name=t", "-c", "user.email=t@t")
    return subprocess.run(
        ["git", *identity, *args], cwd=repo, check=True, capture_output=True, text=True
    ).stdout


def _write(repo: Path, path: str, text: str) -> None:
    (repo / path).parent.mkdir(parents=True, exist_ok=True)
    _ = (repo / path).write_text(text, encoding="utf-8")


def _move(repo: Path, source: str, target: str) -> None:
    (repo / target).parent.mkdir(parents=True, exist_ok=True)
    _ = _git(repo, "mv", source, target)


def _commit(repo: Path, message: str) -> str:
    _ = _git(repo, "add", "-A")
    _ = _git(repo, "commit", "-q", "--allow-empty", "-m", message)
    return _git(repo, "rev-parse", "HEAD").strip()


def check_release(
    repo: Path, test_case: PrebuiltWheelsTestCase
) -> subprocess.CompletedProcess[str]:
    """Commit the built files, then the case's release, and check the release against the build."""
    _ = _git(repo, "init", "-q", "-b", "main")
    for path, text in _BUILT_FILES:
        _write(repo, path, text)
    built: str = _commit(repo, "built")
    for source, target in test_case.moves:
        _move(repo, source, target)
    for path in test_case.deletions:
        (repo / path).unlink()
    for path, text in test_case.changes:
        _write(repo, path, text)
    release: str = _commit(repo, "release")
    return subprocess.run(
        ["bash", str(_SCRIPT), built, release],
        cwd=repo,
        capture_output=True,
        text=True,
        check=False,
    )


def rebuild_paths(output: str) -> list[str]:
    """The paths the check named as ones wheels are built from; none when it named none."""
    return output.partition(_REBUILD_HEADING)[2].split()
