"""What a working tree's route shards break against an earlier commit."""

from __future__ import annotations

import subprocess
from pathlib import Path

from scripts.route_shards._helpers.shards import retirements, shard_digest, shards
from scripts.route_shards.constants import RETIRED_SHARDS_FILE, SHARD_SUFFIXES
from scripts.route_shards.exceptions import ShardMismatch


def _git(*, repository: Path, arguments: tuple[str, ...]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ("git", "-C", str(repository), *arguments), capture_output=True, text=True, check=False
    )


def merge_base(*, repository: Path, base: str) -> str | None:
    """The merge base of `base` and HEAD, absent when there is none."""
    found: subprocess.CompletedProcess[str] = _git(
        repository=repository, arguments=("merge-base", base, "HEAD")
    )
    return found.stdout.strip() if found.returncode == 0 else None


def _base_digests(*, repository: Path, base: str, directory: str) -> frozenset[str]:
    listed: subprocess.CompletedProcess[str] = _git(
        repository=repository, arguments=("ls-tree", "--name-only", f"{base}:{directory}")
    )
    names: list[str] = listed.stdout.splitlines() if listed.returncode == 0 else []
    return frozenset(shard_digest(name=name, directory=directory) for name in names)


def problems(*, repository: Path, base: str) -> list[str]:
    """What the working tree breaks against the commit `base`: each line one broken shard rule."""
    old_text: subprocess.CompletedProcess[str] = _git(
        repository=repository, arguments=("show", f"{base}:{RETIRED_SHARDS_FILE}")
    )
    path: Path = repository / RETIRED_SHARDS_FILE
    try:
        old: tuple[dict[str, str], ...] = (
            retirements(old_text.stdout) if old_text.returncode == 0 else ()
        )
        new: tuple[dict[str, str], ...] = (
            retirements(path.read_text(encoding="utf-8")) if path.exists() else ()
        )
    except ShardMismatch as error:
        return [str(error)]
    found: list[str] = [
        f"{RETIRED_SHARDS_FILE}: removed or changed the retirement of {entry['sha256']}"
        for entry in old
        if entry not in new
    ]
    for directory, suffix in SHARD_SUFFIXES.items():
        try:
            head: frozenset[str] = frozenset(shards(root=repository, directory=directory))
            before: frozenset[str] = _base_digests(
                repository=repository, base=base, directory=directory
            )
        except ShardMismatch as error:
            found.append(str(error))
            continue
        gone: frozenset[str] = frozenset(
            entry["sha256"] for entry in new if entry["directory"] == directory
        )
        found.extend(
            f"{directory}/{digest}{suffix}: deleted, renamed or edited without an entry in "
            f"{RETIRED_SHARDS_FILE}"
            for digest in sorted(before - head - gone)
        )
        found.extend(
            f"{RETIRED_SHARDS_FILE}: retires {entry['sha256']}, which {directory} does not hold"
            for entry in new
            if entry not in old
            and entry["directory"] == directory
            and entry["sha256"] not in before
        )
    return found
