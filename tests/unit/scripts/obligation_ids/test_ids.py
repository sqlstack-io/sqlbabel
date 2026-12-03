"""Each PostgreSQL and SQLite obligation keeps its committed id when the cases change."""

from __future__ import annotations

import tomllib
from collections.abc import Callable
from pathlib import Path

import pytest

from tests.unit.scripts.obligation_ids._test_types import StableIdTestCase
from tests.unit.scripts.obligation_ids.helpers import (
    BUILDS,
    EVERY_KEPT,
    FORM,
    PAST_DROPPED,
    PAST_RETIRED,
    add_early_case,
    retired_list,
    small_root,
)


@pytest.mark.parametrize(
    "test_case",
    (
        StableIdTestCase(
            description="postgres: a case sorting first keeps every committed id, takes the next number",
            dialect="postgres",
            retired=(),
            null_tags='["null"]',
            expected_rows=EVERY_KEPT,
        ),
        StableIdTestCase(
            description="postgres: a retired id is never issued again",
            dialect="postgres",
            retired=(f"{FORM}.t004",),
            null_tags='["null"]',
            expected_rows=PAST_RETIRED,
        ),
        StableIdTestCase(
            description="postgres: a dropped case's id is not given to the new one",
            dialect="postgres",
            retired=(),
            null_tags='["boundary"]',
            expected_rows=PAST_DROPPED,
        ),
        StableIdTestCase(
            description="sqlite: a case sorting first keeps every committed id, takes the next number",
            dialect="sqlite",
            retired=(),
            null_tags='["null"]',
            expected_rows=EVERY_KEPT,
        ),
        StableIdTestCase(
            description="sqlite: a retired id is never issued again",
            dialect="sqlite",
            retired=(f"{FORM}.t004",),
            null_tags='["null"]',
            expected_rows=PAST_RETIRED,
        ),
        StableIdTestCase(
            description="sqlite: a dropped case's id is not given to the new one",
            dialect="sqlite",
            retired=(),
            null_tags='["boundary"]',
            expected_rows=PAST_DROPPED,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_committed_obligations_when_cases_change_then_every_kept_obligation_keeps_its_id(
    tmp_path: Path, test_case: StableIdTestCase
) -> None:
    build, extra = BUILDS[test_case.dialect]
    run: Callable[[list[str] | None], int] = build
    root_arguments: tuple[list[str], Path] = small_root(root=tmp_path, extra=extra)
    arguments: list[str] = root_arguments[0]
    out: Path = root_arguments[1]
    run(arguments)
    add_early_case(root=tmp_path, null_tags=test_case.null_tags)
    arguments += retired_list(root=tmp_path, ids=test_case.retired)

    code: int = run(arguments)

    rows: list[dict[str, str | list[str]]] = tomllib.loads((out / "functions.toml").read_text())[
        "obligation"
    ]
    written: tuple[tuple[object, ...], ...] = tuple(
        (row["id"], tuple(row["cases"])) for row in rows
    )
    assert (code, written, run([*arguments, "--check"])) == (
        0,
        test_case.expected_rows,
        0,
    ), test_case.description
