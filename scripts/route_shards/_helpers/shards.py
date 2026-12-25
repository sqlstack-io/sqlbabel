"""Reading route shards and their retirements from a tree."""

from __future__ import annotations

import hashlib
import re
import tomllib
from pathlib import Path

from scripts.route_shards.constants import (
    DIGEST_PATTERN,
    REQUIRED_FIELDS,
    RETIRED_FIELDS,
    RETIRED_KEY,
    RETIRED_SHARDS_FILE,
    SHARD_SUFFIXES,
)
from scripts.route_shards.exceptions import ShardMismatch


def retirements(text: str) -> tuple[dict[str, str], ...]:
    """The retired-shards entries in `text`, each checked to name a shard folder and a digest."""
    entries: list[dict[str, str]] = tomllib.loads(text).get(RETIRED_KEY, [])
    for entry in entries:
        if (
            not REQUIRED_FIELDS <= entry.keys() <= RETIRED_FIELDS
            or entry["directory"] not in SHARD_SUFFIXES
            or not re.fullmatch(DIGEST_PATTERN, entry["sha256"])
            or not entry["reason"].strip()
        ):
            raise ShardMismatch(f"{RETIRED_SHARDS_FILE}: malformed entry {entry}")
    return tuple(entries)


def retired(*, root: Path, directory: str) -> frozenset[str]:
    """The digests retired from `directory` under `root`."""
    path: Path = root / RETIRED_SHARDS_FILE
    entries: tuple[dict[str, str], ...] = (
        retirements(path.read_text(encoding="utf-8")) if path.exists() else ()
    )
    return frozenset(entry["sha256"] for entry in entries if entry["directory"] == directory)


def shard_digest(*, name: str, directory: str) -> str:
    """The digest a shard's file name claims, failing on any other name."""
    stem, suffix = name[: -len(SHARD_SUFFIXES[directory])], SHARD_SUFFIXES[directory]
    if not name.endswith(suffix) or not re.fullmatch(DIGEST_PATTERN, stem):
        raise ShardMismatch(f"{directory}/{name}: a shard is named <sha256>{suffix}")
    return stem


def shards(*, root: Path, directory: str) -> dict[str, bytes]:
    """Each shard of `directory` under `root` by digest, in name order, checked against its name."""
    gone: frozenset[str] = retired(root=root, directory=directory)
    contents: dict[str, bytes] = {}
    if not (root / directory).is_dir():
        return contents
    for path in sorted((root / directory).iterdir()):
        claimed: str = shard_digest(name=path.name, directory=directory)
        data: bytes = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != claimed:
            raise ShardMismatch(f"{directory}/{path.name}: changed after it was recorded")
        if claimed in gone:
            raise ShardMismatch(f"{directory}/{path.name}: retired in {RETIRED_SHARDS_FILE}")
        contents[claimed] = data
    return contents
