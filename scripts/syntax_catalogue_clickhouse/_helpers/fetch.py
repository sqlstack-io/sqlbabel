"""The private source cache of the pinned reference pages, parser sources and function rows."""

from __future__ import annotations

import hashlib
import json
import subprocess
import time
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import cast

from scripts.syntax_catalogue_clickhouse.constants import (
    API_TREE,
    CLICKHOUSE_COMMIT,
    CLICKHOUSE_DIR,
    CLICKHOUSE_RELEASE,
    CLICKHOUSE_REPO,
    CLICKHOUSE_TAG,
    DOCKER_RUN,
    DOCS_COMMIT,
    DOCS_REPO,
    DOCS_SITE_DIR,
    DOCS_SITE_FILES,
    ENGINE_DIGEST,
    ENGINE_IMAGE,
    FETCH_ATTEMPTS,
    FETCH_PAUSE_SECONDS,
    FETCH_RECORD,
    FETCH_TIMEOUT_SECONDS,
    FETCH_WORKERS,
    FUNCTIONS_FILE,
    FUNCTIONS_QUERY,
    GIT_BLOB,
    GIT_BLOB_HEADER,
    LOCAL_COMMAND,
    RAW_FILE,
    REFERENCE_DIR,
    SOURCE_TREES,
    USER_AGENT,
    UTC_FORMAT,
    VERSION_QUERY,
)
from scripts.syntax_catalogue_clickhouse.exceptions import ClickHouseCatalogueError
from scripts.syntax_catalogue_clickhouse.types import Row


def sha256(data: bytes) -> str:
    """The SHA-256 of bytes, in hex."""
    return hashlib.sha256(data).hexdigest()


def git_blob_sha(data: bytes) -> str:
    """The Git object id of a file's bytes, which a tree listing names it by."""
    header: bytes = GIT_BLOB_HEADER.format(size=len(data)).encode()
    return hashlib.sha1(header + data, usedforsecurity=False).hexdigest()


def download(url: str) -> bytes:
    """One URL's body, retried with a growing pause; a file that never answers stops the fetch."""
    request: urllib.request.Request = urllib.request.Request(
        url, headers={"User-Agent": USER_AGENT}
    )
    for attempt in range(FETCH_ATTEMPTS):
        try:
            with urllib.request.urlopen(request, timeout=FETCH_TIMEOUT_SECONDS) as response:
                return response.read()
        except (urllib.error.URLError, TimeoutError) as error:
            if attempt + 1 == FETCH_ATTEMPTS:
                raise ClickHouseCatalogueError(f"{url}: {error}") from error
            time.sleep(FETCH_PAUSE_SECONDS * 2 ** (attempt + 3))
    raise ClickHouseCatalogueError(f"{url}: no answer")


def tree_blobs(*, repo: str, commit: str, path: str) -> dict[str, str]:
    """Every file under a directory of a commit, by repository path, with its Git object id."""
    listing: Row = json.loads(download(API_TREE.format(repo=repo, commit=commit, path=path)))
    if listing.get("truncated"):
        raise ClickHouseCatalogueError(f"{repo} {path}: the tree listing is truncated")
    return {
        f"{path}/{entry['path']}": str(entry["sha"])
        for entry in cast(list[Row], listing["tree"])
        if entry["type"] == GIT_BLOB
    }


def _pinned_tree() -> dict[str, str]:
    """The ClickHouse files the pin keeps: each listed tree's files that its pattern selects."""
    wanted: dict[str, str] = {}
    for directory, pattern in SOURCE_TREES:
        found: dict[str, str] = tree_blobs(
            repo=CLICKHOUSE_REPO, commit=CLICKHOUSE_COMMIT, path=directory
        )
        wanted |= {
            path: sha
            for path, sha in found.items()
            if pattern.fullmatch(path.removeprefix(directory + "/"))
        }
    return wanted


def _fetch_files(*, cache: Path, repo: str, commit: str, files: dict[str, str]) -> dict[str, str]:
    """Download each file into the cache, check its Git object id, and return its SHA-256."""

    def one(path: str) -> tuple[str, str]:
        body: bytes = download(RAW_FILE.format(repo=repo, commit=commit, path=path))
        expected: str = files[path]
        if expected and git_blob_sha(body) != expected:
            raise ClickHouseCatalogueError(f"{repo} {path}: not the object the tree lists")
        target: Path = cache / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(body)
        time.sleep(FETCH_PAUSE_SECONDS)
        return path, sha256(body)

    with ThreadPoolExecutor(max_workers=FETCH_WORKERS) as pool:
        return dict(pool.map(one, sorted(files)))


def _engine_rows(docker: list[str]) -> tuple[str, bytes]:
    """The pinned server's version and its system.functions rows, from a one-shot local run."""
    image: str = f"{ENGINE_IMAGE.split(':', 1)[0]}@{ENGINE_DIGEST}"

    def run(query: str) -> bytes:
        command: list[str] = [*docker, *DOCKER_RUN, image, *LOCAL_COMMAND, query]
        return subprocess.run(command, check=True, capture_output=True).stdout

    version: str = run(VERSION_QUERY).decode().strip()
    if version != CLICKHOUSE_RELEASE:
        raise ClickHouseCatalogueError(f"{image}: version() is {version}, not {CLICKHOUSE_RELEASE}")
    return version, run(FUNCTIONS_QUERY)


def fetch(*, cache: Path, docker: list[str]) -> Path:
    """Fill an empty cache with the reference pages, parser sources and system.functions rows."""
    if cache.exists() and any(cache.iterdir()):
        raise ClickHouseCatalogueError(f"{cache}: not empty; fetch into an empty directory")
    cache.mkdir(parents=True, exist_ok=True)
    retrieved: str = time.strftime(UTC_FORMAT, time.gmtime())
    clickhouse: dict[str, str] = _fetch_files(
        cache=cache / CLICKHOUSE_DIR,
        repo=CLICKHOUSE_REPO,
        commit=CLICKHOUSE_COMMIT,
        files=_pinned_tree(),
    )
    site: dict[str, str] = _fetch_files(
        cache=cache / DOCS_SITE_DIR,
        repo=DOCS_REPO,
        commit=DOCS_COMMIT,
        files=dict.fromkeys(DOCS_SITE_FILES, ""),
    )
    version, functions = _engine_rows(docker)
    (cache / FUNCTIONS_FILE).write_bytes(functions)
    record: Row = {
        "retrieved_utc": retrieved,
        "clickhouse_repo": CLICKHOUSE_REPO,
        "clickhouse_tag": CLICKHOUSE_TAG,
        "clickhouse_commit": CLICKHOUSE_COMMIT,
        "clickhouse_files": clickhouse,
        "docs_repo": DOCS_REPO,
        "docs_commit": DOCS_COMMIT,
        "docs_files": site,
        "engine_image": ENGINE_IMAGE,
        "engine_digest": ENGINE_DIGEST,
        "engine_version": version,
        "functions_sha256": sha256(functions),
        "functions_rows": len(functions.splitlines()),
    }
    (cache / FETCH_RECORD).write_text(json.dumps(record, indent=1, sort_keys=True) + "\n")
    return cache


def clickhouse_files(record: Row) -> dict[str, str]:
    """The fetch record's ClickHouse files, each repository path with its SHA-256."""
    return cast(dict[str, str], record["clickhouse_files"])


def page_paths(record: Row) -> list[str]:
    """The pinned reference pages, as paths under docs/en/sql-reference without the suffix."""
    return sorted(
        path.removeprefix(REFERENCE_DIR + "/").rsplit(".", 1)[0]
        for path in clickhouse_files(record)
        if path.startswith(REFERENCE_DIR + "/")
    )


def pinned(cache: Path) -> tuple[Row, str]:
    """The fetch record after checking every cached file against it, and its retrieval time."""
    path: Path = cache / FETCH_RECORD
    if not path.exists():
        raise ClickHouseCatalogueError(f"{path}: missing; run the fetch first")
    record: Row = json.loads(path.read_text())
    for directory, key in ((CLICKHOUSE_DIR, "clickhouse_files"), (DOCS_SITE_DIR, "docs_files")):
        for name, digest in cast(dict[str, str], record[key]).items():
            if sha256((cache / directory / name).read_bytes()) != digest:
                raise ClickHouseCatalogueError(f"{name}: cached file changed since the fetch")
    if sha256((cache / FUNCTIONS_FILE).read_bytes()) != record["functions_sha256"]:
        raise ClickHouseCatalogueError(f"{FUNCTIONS_FILE}: changed since the fetch")
    return record, str(record["retrieved_utc"])


def index_rows(*, record: Row, pages: dict[str, str]) -> list[Row]:
    """Name and SHA-256 of the page set, the function rows, the generator and each source file."""
    page_set: str = "".join(f"{digest}  {path}\n" for path, digest in sorted(pages.items()))
    rows: list[Row] = [
        {
            "name": f"{record['clickhouse_repo']} {record['clickhouse_tag']} "
            f"({record['clickhouse_commit']}) {REFERENCE_DIR}: {len(pages)} pages, each rendered "
            "as the docs build renders it, as `<sha256>  <path>` lines",
            "sha256": hashlib.sha256(page_set.encode()).hexdigest(),
        },
        {
            "name": f"system.functions of {record['engine_image']} ({record['engine_digest']}), "
            f"version() {record['engine_version']}: {record['functions_rows']} rows as "
            "JSONEachRow",
            "sha256": str(record["functions_sha256"]),
        },
    ]
    rows += [
        {
            "name": f"{record['docs_repo']} ({record['docs_commit']}) {name}",
            "sha256": digest,
        }
        for name, digest in sorted(cast(dict[str, str], record["docs_files"]).items())
    ]
    rows += [
        {
            "name": f"{record['clickhouse_repo']} {record['clickhouse_tag']} "
            f"({record['clickhouse_commit']}) {name}",
            "sha256": digest,
        }
        for name, digest in sorted(clickhouse_files(record).items())
        if not name.startswith(REFERENCE_DIR + "/")
    ]
    return rows
