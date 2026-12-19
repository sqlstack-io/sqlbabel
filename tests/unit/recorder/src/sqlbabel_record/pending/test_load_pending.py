"""Loading pending case files."""

from __future__ import annotations

from pathlib import Path

import pytest

from tests.unit.recorder.src.sqlbabel_record.pending._test_types import LoadPendingTestCase
from tests.unit.recorder.src.sqlbabel_record.pending.helpers import (
    CASE_HASH,
    CONSTRAINT_EFFECT,
    PENDING_FILE,
    STORAGE_EFFECT,
    references,
)


@pytest.mark.parametrize(
    "test_case",
    (
        LoadPendingTestCase(
            description="a file as sqlbabel pending writes it loads",
            file_name=f"{CASE_HASH}.json",
            replace="",
            with_text="",
            expected_references=("numeric/addition.toml#mixed_scales",),
        ),
        LoadPendingTestCase(
            description="the recorder hashes catalogue, table and names in the builder's order",
            file_name=f"{CASE_HASH}.json",
            replace='"source_sql": "SELECT 1 AS ordinal"',
            with_text=CONSTRAINT_EFFECT,
            expected_references=("numeric/addition.toml#mixed_scales",),
        ),
        LoadPendingTestCase(
            description="the builder binds format metadata, stage metadata and staged rows in order",
            file_name=f"{CASE_HASH}.json",
            replace='"source_sql": "SELECT 1 AS ordinal"',
            with_text=STORAGE_EFFECT,
            expected_references=("numeric/addition.toml#mixed_scales",),
        ),
        LoadPendingTestCase(
            description="a changed stage invalidates the row probe even with the same metadata",
            file_name=f"{CASE_HASH}.json",
            replace='"source_sql": "SELECT 1 AS ordinal"',
            with_text=STORAGE_EFFECT.replace("@inbox", "@archive"),
            expected_references=None,
        ),
        LoadPendingTestCase(
            description="a different key invalidates the state hash",
            file_name=f"{CASE_HASH}.json",
            replace='"source_sql": "SELECT 1 AS ordinal"',
            with_text=CONSTRAINT_EFFECT.replace("'orders_key'", "'other_key'"),
            expected_references=None,
        ),
        LoadPendingTestCase(
            description="files not named by a case hash are ignored",
            file_name="notes.json",
            replace="",
            with_text="",
            expected_references=(),
        ),
        LoadPendingTestCase(
            description="a file whose name and hash differ is rejected",
            file_name=f"{'0' * 64}.json",
            replace="",
            with_text="",
            expected_references=None,
        ),
        LoadPendingTestCase(
            description="a typing case may ask for no values",
            file_name=f"{CASE_HASH}.json",
            replace='"format": 1,',
            with_text='"format": 1, "values": false,',
            expected_references=("numeric/addition.toml#mixed_scales",),
        ),
        LoadPendingTestCase(
            description="values must be a boolean",
            file_name=f"{CASE_HASH}.json",
            replace='"format": 1,',
            with_text='"format": 1, "values": "no",',
            expected_references=None,
        ),
        LoadPendingTestCase(
            description="a case may declare that Snowflake refuses to compile it",
            file_name=f"{CASE_HASH}.json",
            replace='"format": 1,',
            with_text='"format": 1, "compile_error": true,',
            expected_references=("numeric/addition.toml#mixed_scales",),
        ),
        LoadPendingTestCase(
            description="compile_error must be a boolean",
            file_name=f"{CASE_HASH}.json",
            replace='"format": 1,',
            with_text='"format": 1, "compile_error": "yes",',
            expected_references=None,
        ),
        LoadPendingTestCase(
            description="a case may run setup statements before its query",
            file_name=f"{CASE_HASH}.json",
            replace='"format": 1,',
            with_text='"format": 1, "setup": ["CREATE TABLE t (c NUMBER)"],',
            expected_references=("numeric/addition.toml#mixed_scales",),
        ),
        LoadPendingTestCase(
            description="setup must be a list of statements",
            file_name=f"{CASE_HASH}.json",
            replace='"format": 1,',
            with_text='"format": 1, "setup": "CREATE TABLE t (c NUMBER)",',
            expected_references=None,
        ),
        LoadPendingTestCase(
            description="a file with both setup and functions is rejected",
            file_name=f"{CASE_HASH}.json",
            replace='"format": 1,',
            with_text='"format": 1, "setup": ["CREATE TABLE t (c NUMBER)"], "setup_sql": [],',
            expected_references=None,
        ),
        LoadPendingTestCase(
            description="an unknown key is rejected",
            file_name=f"{CASE_HASH}.json",
            replace='"format": 1,',
            with_text='"format": 1, "tolerance": 1,',
            expected_references=None,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_pending_file_when_loading_then_only_exact_case_files_load(
    test_case: LoadPendingTestCase, tmp_path: Path
) -> None:
    loaded: tuple[str, ...] | None = references(
        directory=tmp_path,
        file_name=test_case.file_name,
        text=PENDING_FILE.replace(test_case.replace, test_case.with_text, 1),
    )

    assert loaded == test_case.expected_references
