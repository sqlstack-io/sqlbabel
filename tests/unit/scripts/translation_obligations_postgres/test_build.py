"""A signed group's statements and the PostgreSQL translation obligations that cite them."""

from __future__ import annotations

import tomllib
from pathlib import Path

import pytest

from scripts.translation_obligations_postgres.main.build import run_build
from tests.unit.scripts.obligation_ids.helpers import small_root
from tests.unit.scripts.translation_obligations_postgres._test_types import SignedGroupTestCase
from tests.unit.scripts.translation_obligations_postgres.helpers import (
    EVERY_CASE,
    WITHOUT_GROUPED,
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
    arguments, out = small_root(root=tmp_path, extra=())
    arguments += signed_group(root=tmp_path, group=test_case.group)

    code: int = run_build(arguments)

    rows: list[dict[str, list[str]]] = tomllib.loads((out / "functions.toml").read_text())[
        "obligation"
    ]
    cited: tuple[str, ...] = tuple(case for row in rows for case in row["cases"])
    assert (code, cited) == (0, test_case.expected_cases), test_case.description
