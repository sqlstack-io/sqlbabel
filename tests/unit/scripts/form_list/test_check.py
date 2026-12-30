"""The form list check over a small valid list and single edits that break it."""

from __future__ import annotations

from pathlib import Path

import pytest

from tests.unit.scripts.form_list._test_types import FormListTestCase
from tests.unit.scripts.form_list.helpers import CATALOGUE, FEATURES, FORMS, check_after

_DIVIDE: str = """[[form]]
name = "Divide"
group = "numbers"
origin = "snowflake"
tested_on = "duckdb"
"""
_SPELLINGS: str = "coverage/forms/spellings.toml"


@pytest.mark.parametrize(
    "test_case",
    (
        FormListTestCase(
            "a complete list passes, with a renamed feature's old id left out",
            FORMS,
            "",
            "",
            0,
            "passed, 2 forms, 2 features listed and 1 refused",
        ),
        FormListTestCase(
            "a dropped form fails",
            FORMS,
            _DIVIDE,
            "",
            1,
            "1 forms, expected 2",
        ),
        FormListTestCase(
            "a form replaced by a copy of another fails",
            FORMS,
            'name = "Divide"',
            'name = "Add"',
            1,
            "spelling of unknown form 'Divide'",
        ),
        FormListTestCase(
            "a form moved to an undeclared group fails",
            FORMS,
            'group = "numbers"',
            'group = "later"',
            1,
            "group 'later' has 1 forms, expected 0",
        ),
        FormListTestCase(
            "a form with nothing behind it fails",
            _SPELLINGS,
            '"Divide"',
            '"Add"',
            1,
            "form 'Divide' has no feature and no spelling",
        ),
        FormListTestCase(
            "a feature new to the catalogue fails until it has a place",
            CATALOGUE,
            '"absent_from_source"',
            '"catalogued"',
            1,
            "duckdb: dd.old-add has no place",
        ),
        FormListTestCase(
            "a feature moved from listed to refused changes the approved totals",
            FEATURES,
            '"dd.integer" = ["Types"]\n[refused]\n',
            '[refused]\n"dd.integer" = "admin"\n',
            1,
            "duckdb: 1 listed and 2 refused, expected 2 and 1",
        ),
        FormListTestCase(
            "a feature under a form that does not exist fails",
            FEATURES,
            '["Add"]',
            '["Add", "Sum"]',
            1,
            "duckdb: dd.add is listed under no form or an unknown one",
        ),
        FormListTestCase(
            "a feature listed under nothing fails",
            FEATURES,
            '["Add"]',
            "[]",
            1,
            "duckdb: dd.add is listed under no form or an unknown one",
        ),
        FormListTestCase(
            "a refusal needs a known reason",
            FEATURES,
            '"admin"',
            '"later"',
            1,
            "duckdb: dd.checkpoint is refused for an unknown reason",
        ),
        FormListTestCase(
            "an invented feature fails",
            FEATURES,
            '"dd.integer"',
            '"dd.imagined"',
            1,
            "duckdb: dd.imagined is not in the catalogue",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_one_edit_when_checking_the_form_list_then_only_a_complete_list_passes(
    test_case: FormListTestCase, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    exit_code: int = check_after(
        root=tmp_path, path=test_case.path, old=test_case.old, new=test_case.new
    )
    assert exit_code == test_case.expected_exit, test_case.description
    assert test_case.expected_fragment in capsys.readouterr().err
