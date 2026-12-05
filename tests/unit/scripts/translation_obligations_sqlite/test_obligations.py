"""Which SQLite cases the translation obligation builder cites."""

from __future__ import annotations

from pathlib import Path

import pytest

from scripts.translation_obligations_sqlite._helpers.obligations import family_entries
from scripts.translation_obligations_sqlite.types import Entry
from tests.unit.scripts.translation_obligations_sqlite._test_types import RetainedCategoryTestCase

FORM: str = "sl.ddl.table-options"
CASE_FILE: str = """category = "{category}"
construct = "sl.ddl.table-options"
session_profile = "sqlite-default-v1"

[[case]]
id = "e001"
description = "a table option."
columns = []
rows = []
setup = ["CREATE TABLE t (a INTEGER PRIMARY KEY) WITHOUT ROWID"]
tags = ["effect"]

[case.effect]
statements = ["INSERT INTO t VALUES (1)"]
state = [{{ table = "t" }}]
"""


@pytest.mark.parametrize(
    "test_case",
    (
        RetainedCategoryTestCase(
            description="an effect file's case is cited",
            category="effect",
            expected_references=["cases/translation/ddl/table-options.toml#e001"],
        ),
        RetainedCategoryTestCase(
            description="a retained file's effect case cites nothing",
            category="retained",
            expected_references=[],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_tagged_effect_case_when_building_then_only_a_retained_file_leaves_it_uncited(
    tmp_path: Path, test_case: RetainedCategoryTestCase
) -> None:
    directory: Path = tmp_path / "translation" / "ddl"
    directory.mkdir(parents=True)
    (directory / "table-options.toml").write_text(CASE_FILE.format(category=test_case.category))

    entries: dict[str, list[Entry]] = family_entries(cases=tmp_path, live={FORM})

    assert [
        reference for _, reference, _, _ in entries.get("ddl", [])
    ] == test_case.expected_references
