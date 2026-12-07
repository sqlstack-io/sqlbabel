"""The build refuses an operand that would take the shared default fill instead of its documented type."""

from __future__ import annotations

import re

import pytest

from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig
from scripts.syntax_obligations_bigquery._helpers import adapt
from scripts.syntax_obligations_bigquery.constants import BQ_CASED_KEYWORD, UNKNOWN_FILL_TYPE
from tests.unit.scripts.syntax_obligations_bigquery._test_types import (
    UnknownFillRefusalTestCase,
    UnknownFillTestCase,
)
from tests.unit.scripts.syntax_obligations_bigquery.helpers import ROOT

AI_SCORE: str = "bq.functions.bqml.ai-score"


@pytest.mark.parametrize(
    "test_case",
    (
        UnknownFillTestCase(
            description="every operand of the committed root has a typed fill",
            dropped_form_fills="",
            cased_keyword=BQ_CASED_KEYWORD.pattern,
            expected_found=[],
        ),
        UnknownFillTestCase(
            description="AI.SCORE without its typed fills leaves its prompt to the default",
            dropped_form_fills=AI_SCORE,
            cased_keyword=BQ_CASED_KEYWORD.pattern,
            expected_found=[f"{AI_SCORE} <prompt>"],
        ),
        UnknownFillTestCase(
            description="a statement's operand is checked as a function's is",
            dropped_form_fills="bq.utility.call",
            cased_keyword=BQ_CASED_KEYWORD.pattern,
            expected_found=["bq.utility.call <procedure_argument>"],
        ),
        UnknownFillTestCase(
            description="an option name not read as a keyword would be filled as an identifier",
            dropped_form_fills="",
            cased_keyword="threshold|description|synonyms|extensions",
            expected_found=["bq.query.aggregation-threshold privacy_unit_column ="],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_root_when_checking_fills_then_untyped_operands_are_named(
    test_case: UnknownFillTestCase, monkeypatch: pytest.MonkeyPatch
) -> None:
    fills: dict[str, dict[str, str]] = dict(adapt.FORM_FILLS)
    fills.pop(test_case.dropped_form_fills, None)
    monkeypatch.setattr(adapt, "FORM_FILLS", fills)
    monkeypatch.setattr(adapt, "BQ_CASED_KEYWORD", re.compile(test_case.cased_keyword))
    config: DialectConfig = adapt.bigquery_config(ROOT)[0]

    found: list[str] = adapt.unknown_fills(root=ROOT, config=config)

    assert found == test_case.expected_found


@pytest.mark.parametrize(
    "test_case",
    (
        UnknownFillRefusalTestCase(
            description="the build stops on an operand left to the default fill and names it",
            dropped_form_fills=AI_SCORE,
            expected_error=f"{UNKNOWN_FILL_TYPE}{AI_SCORE} <prompt>",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_untyped_operand_when_building_then_the_build_refuses(
    test_case: UnknownFillRefusalTestCase, monkeypatch: pytest.MonkeyPatch
) -> None:
    fills: dict[str, dict[str, str]] = dict(adapt.FORM_FILLS)
    fills.pop(test_case.dropped_form_fills)
    monkeypatch.setattr(adapt, "FORM_FILLS", fills)
    config: DialectConfig = adapt.bigquery_config(ROOT)[0]

    with pytest.raises(ObligationError, match=re.escape(test_case.expected_error)):
        adapt.refuse_unknown_fills(root=ROOT, config=config)
