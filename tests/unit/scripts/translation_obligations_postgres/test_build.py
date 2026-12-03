"""Tests of the PostgreSQL translation obligation build."""

from __future__ import annotations

import tomllib
from pathlib import Path

import pytest

from scripts.translation_obligations_postgres.main.build import run_build
from tests.unit.scripts.translation_obligations_postgres._test_types import StableIdTestCase
from tests.unit.scripts.translation_obligations_postgres.helpers import (
    EARLY,
    FIRST,
    NULL,
    WRONG_KIND,
    add_early_case,
    retired_list,
    small_root,
)


@pytest.mark.parametrize(
    "test_case",
    (
        StableIdTestCase(
            description="a case sorting first keeps every committed id and takes the next number",
            retired=(),
            null_tags='["null"]',
            expected_rows=(
                ("pg.functions.math.abs.t004", (EARLY,)),
                ("pg.functions.math.abs.t001", (FIRST,)),
                ("pg.functions.math.abs.t002", (NULL,)),
                ("pg.functions.math.abs.t003", (WRONG_KIND,)),
            ),
        ),
        StableIdTestCase(
            description="a retired id is never issued again",
            retired=("pg.functions.math.abs.t004",),
            null_tags='["null"]',
            expected_rows=(
                ("pg.functions.math.abs.t005", (EARLY,)),
                ("pg.functions.math.abs.t001", (FIRST,)),
                ("pg.functions.math.abs.t002", (NULL,)),
                ("pg.functions.math.abs.t003", (WRONG_KIND,)),
            ),
        ),
        StableIdTestCase(
            description="a dropped case's id is not given to the new one",
            retired=("pg.functions.math.abs.t002",),
            null_tags='["boundary"]',
            expected_rows=(
                ("pg.functions.math.abs.t004", (EARLY,)),
                ("pg.functions.math.abs.t001", (FIRST,)),
                ("pg.functions.math.abs.t003", (WRONG_KIND,)),
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_committed_obligations_when_cases_change_then_every_kept_obligation_keeps_its_id(
    tmp_path: Path, test_case: StableIdTestCase
) -> None:
    arguments, out = small_root(root=tmp_path)
    run_build(arguments)
    add_early_case(root=tmp_path, null_tags=test_case.null_tags)
    arguments += retired_list(root=tmp_path, ids=test_case.retired)

    code: int = run_build(arguments)

    rows: list[dict[str, str | list[str]]] = tomllib.loads((out / "functions.toml").read_text())[
        "obligation"
    ]
    written: tuple[tuple[object, ...], ...] = tuple(
        (row["id"], tuple(row["cases"])) for row in rows
    )
    assert (code, written, run_build([*arguments, "--check"])) == (
        0,
        test_case.expected_rows,
        0,
    ), test_case.description
