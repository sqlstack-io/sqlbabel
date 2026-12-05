"""Which SQLite cases the translation obligation builder cites."""

from __future__ import annotations

from pathlib import Path

import pytest

from scripts.translation_obligations_sqlite._helpers.obligations import family_entries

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
    ("category", "expected"),
    (
        ("effect", ["cases/translation/ddl/table-options.toml#e001"]),
        ("retained", []),
    ),
    ids=("an effect file's case is cited", "a retained file's effect case cites nothing"),
)
def test_given_a_tagged_effect_case_when_building_then_only_a_retained_file_leaves_it_uncited(
    tmp_path: Path, category: str, expected: list[str]
) -> None:
    directory: Path = tmp_path / "translation" / "ddl"
    directory.mkdir(parents=True)
    (directory / "table-options.toml").write_text(CASE_FILE.format(category=category))

    entries = family_entries(cases=tmp_path, live={FORM})

    assert [reference for _, reference, _, _ in entries.get("ddl", [])] == expected
