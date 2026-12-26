"""A throwaway repository with two revisions of the frozen lists, and route reports for each."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

FENSU: str = """[targets.rust.rule_options.XSQ011]
formula_matchers = [{entries}]
"""


def git(*, repository: Path, arguments: tuple[str, ...]) -> str:
    """Run git in `repository` and return what it printed."""
    return subprocess.run(
        ("git", "-C", str(repository), *arguments), capture_output=True, text=True, check=True
    ).stdout.strip()


def repository(*, root: Path) -> Path:
    """An empty repository with a committer."""
    path: Path = root / "repo"
    path.mkdir()
    git(repository=path, arguments=("init", "-q"))
    git(repository=path, arguments=("config", "user.name", "t"))
    git(repository=path, arguments=("config", "user.email", "t@t"))
    return path


def commit(
    *,
    repository: Path,
    matchers: tuple[str, ...],
    files: dict[str, int],
    deleted: tuple[str, ...] = (),
) -> str:
    """Commit `files` of the given line counts and the matcher list, without `deleted`."""
    for name, lines in files.items():
        (repository / name).write_text("x\n" * lines)
    for name in deleted:
        (repository / name).unlink()
    (repository / "fensu.toml").write_text(
        FENSU.format(entries=", ".join(json.dumps(m) for m in matchers))
    )
    git(repository=repository, arguments=("add", "-A"))
    git(repository=repository, arguments=("commit", "-qm", "c"))
    return git(repository=repository, arguments=("rev-parse", "HEAD"))


def reports(*, directory: Path, candidates: tuple[str, ...]) -> Path:
    """A Databricks route report crediting `candidates`, two of them through steps."""
    directory.mkdir()
    summary: dict[str, object] = {"mismatches": 0, "credit": {"stepped": 2, "native": 1}}
    report: dict[str, object] = {
        "default": {"candidates": list(candidates)},
        "allowed": {"candidates": list(candidates)},
        "summary": {"default": summary, "allowed": summary},
    }
    (directory / "databricks.json").write_text(json.dumps(report))
    return directory
