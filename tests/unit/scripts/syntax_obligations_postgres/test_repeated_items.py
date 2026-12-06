"""The PostgreSQL build refuses an accept case that writes one named list item twice."""

from __future__ import annotations

import re
from pathlib import Path

import pytest

from scripts.grammar_obligations.exceptions import ObligationError
from scripts.syntax_obligations_postgres.constants import FAMILIES
from scripts.syntax_obligations_postgres.main.build import run_build
from tests.unit.scripts.syntax_obligations_postgres._test_types import RepeatedItemTestCase

DROP_GADGET_CATALOGUE: str = """
[[form]]
id = "pg.ddl.drop-gadget"
family = "ddl"
source = "doc.sql-dropgadget"
anchor = "Synopsis"
kind = "statement"
grammar = ["DROP GADGET <operator_name> [, ...]"]
uses = []
status = "catalogued"
"""


@pytest.mark.parametrize(
    "test_case",
    (
        RepeatedItemTestCase(
            description="an operator list whose name has no number to move on",
            catalogue=DROP_GADGET_CATALOGUE,
            expected_message="accept cases that repeat a named list item:\nDROP GADGET + , + repeats +",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_list_of_an_unnumbered_name_when_building_postgres_then_the_build_refuses(
    test_case: RepeatedItemTestCase, tmp_path: Path
) -> None:
    catalogues: dict[str, str] = {
        **dict.fromkeys(FAMILIES, "form = []\n"),
        "ddl": test_case.catalogue,
    }
    (tmp_path / "catalogue").mkdir()
    written: list[int] = [
        (tmp_path / "catalogue" / f"{family}.toml").write_text(text)
        for family, text in catalogues.items()
    ]
    (tmp_path / "focus.toml").write_text('[[focus]]\nform = "pg.ddl.drop-gadget"\n')

    with pytest.raises(ObligationError, match=re.escape(test_case.expected_message)):
        run_build(["--root", str(tmp_path), "--focus", str(tmp_path / "focus.toml")])
    assert len(written) == len(FAMILIES)
