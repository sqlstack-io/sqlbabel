"""A signed group's statements and the PostgreSQL translation obligations that cite them."""

from __future__ import annotations

import tomllib
from itertools import chain
from pathlib import Path

import pytest

from scripts.translation_obligations_postgres.main.build import run_build
from tests.unit.scripts.obligation_ids.helpers import FIRST, NULL, OTHER, small_root
from tests.unit.scripts.translation_obligations_postgres._test_types import (
    RowsCitationTestCase,
    SignedGroupTestCase,
)
from tests.unit.scripts.translation_obligations_postgres.helpers import (
    EVERY_CASE,
    ROWS,
    WITHOUT_GROUPED,
    add_rows_cases,
    signed_group,
)


@pytest.mark.parametrize(
    "test_case",
    (
        SignedGroupTestCase(
            description="a signed declared divergence sets its statement aside, uncited",
            group="declared",
            expected_cases=WITHOUT_GROUPED,
        ),
        SignedGroupTestCase(
            description="a signed convert refusal keeps its statement's obligation",
            group="refused",
            expected_cases=EVERY_CASE,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_signed_group_when_built_then_only_a_declared_divergence_drops_its_obligation(
    tmp_path: Path, test_case: SignedGroupTestCase
) -> None:
    root_arguments: tuple[list[str], Path] = small_root(root=tmp_path, extra=())
    out: Path = root_arguments[1]
    arguments: list[str] = root_arguments[0] + signed_group(root=tmp_path, group=test_case.group)

    code: int = run_build(arguments)

    rows: list[dict[str, list[str]]] = tomllib.loads((out / "functions.toml").read_text())[
        "obligation"
    ]
    cited: tuple[str, ...] = tuple(chain.from_iterable(row["cases"] for row in rows))
    assert (code, cited) == (0, test_case.expected_cases), test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        RowsCitationTestCase(
            description="the integer case raised: its rows case cites beside it and no id moves",
            outcome="error",
            queries=("", ""),
            expected_rows=(
                ("functions.abs.t004", (f"{ROWS}#p002",)),
                ("functions.abs.t001", (FIRST, f"{ROWS}#p001")),
                ("functions.abs.t002", (NULL,)),
                ("functions.abs.t003", (OTHER,)),
            ),
        ),
        RowsCitationTestCase(
            description="the integer case returned rows: the rows case stands alone, then and after",
            outcome="rows",
            queries=("", ""),
            expected_rows=(
                ("functions.abs.t004", (f"{ROWS}#p001",)),
                ("functions.abs.t005", (f"{ROWS}#p002",)),
                ("functions.abs.t001", (FIRST,)),
                ("functions.abs.t002", (NULL,)),
                ("functions.abs.t003", (OTHER,)),
            ),
        ),
        RowsCitationTestCase(
            description="the integer case raised, but the rows case runs another query: it stands alone",
            outcome="error",
            queries=("", "SELECT abs ( x1 ) + 1 AS r FROM input"),
            expected_rows=(
                ("functions.abs.t004", (f"{ROWS}#p001",)),
                ("functions.abs.t005", (f"{ROWS}#p002",)),
                ("functions.abs.t001", (FIRST,)),
                ("functions.abs.t002", (NULL,)),
                ("functions.abs.t003", (OTHER,)),
            ),
        ),
        RowsCitationTestCase(
            description="the queries differ only in spacing inside a literal: the rows case stands alone",
            outcome="error",
            queries=("SELECT x1 || 'a  b' AS r", "SELECT x1 || 'a b' AS r"),
            expected_rows=(
                ("functions.abs.t004", (f"{ROWS}#p001",)),
                ("functions.abs.t005", (f"{ROWS}#p002",)),
                ("functions.abs.t001", (FIRST,)),
                ("functions.abs.t002", (NULL,)),
                ("functions.abs.t003", (OTHER,)),
            ),
        ),
        RowsCitationTestCase(
            description="the queries differ only in spacing outside quotes: the rows case cites beside",
            outcome="error",
            queries=("SELECT abs ( x1 , 'a  b' ) AS r", "SELECT abs(x1,'a  b')  AS r"),
            expected_rows=(
                ("functions.abs.t004", (f"{ROWS}#p002",)),
                ("functions.abs.t001", (FIRST, f"{ROWS}#p001")),
                ("functions.abs.t002", (NULL,)),
                ("functions.abs.t003", (OTHER,)),
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_rows_cases_when_built_then_each_cites_beside_a_type_case_that_returned_no_rows(
    tmp_path: Path, test_case: RowsCitationTestCase
) -> None:
    arguments, out = small_root(root=tmp_path, extra=())
    run_build(arguments)
    run_build(
        [
            *arguments,
            *add_rows_cases(root=tmp_path, outcome=test_case.outcome, queries=test_case.queries),
        ]
    )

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
